// SPDX-License-Identifier: GPL-3.0-or-later
//! Portable FORMO resource bundle v1. The host handles bytes only. Never
//! extract files, resolve paths from an archive, or run provider code.
use super::{data::Budget, fail, resources::payload, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use formo_api::{
    Failure, Resource, ResourceDependency, ResourceRef, MAX_BUNDLE_BYTES, MAX_DOCUMENT_DATA_BYTES,
    MAX_RESOURCES,
};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const MANIFEST: &str = "manifest.json";
const FORMAT: &str = "formo-resource-bundle";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    format_version: u32,
    root: ResourceRef,
    entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(rename = "ref")]
    reference: ResourceRef,
    payload: String,
    dependencies: Vec<ResourceDependency>,
}

fn invalid<T>(_: T) -> Failure {
    Failure::new("bundle", "Invalid or damaged .iglib resource bundle.")
}

fn name(i: usize) -> String {
    format!("resources/{i:04}.bin")
}

fn read(archive: &mut ZipArchive<Cursor<&[u8]>>, path: &str) -> Result<Vec<u8>> {
    read_limited(archive, path, MAX_DOCUMENT_DATA_BYTES)
}

pub(super) fn read_limited(
    archive: &mut ZipArchive<Cursor<&[u8]>>, path: &str, limit: usize,
) -> Result<Vec<u8>> {
    // A raw name lookup selects the exact encoded member. Read by index, as
    // by_name_raw would also bypass decompression and the checksum reader.
    let index = archive
        .index_for_name_raw(path.as_bytes())
        .ok_or_else(|| invalid(()))?;
    let options = zip::ZipReadOptions::new().enforce_header_consistency(true);
    let file = archive
        .by_index_with_options(index, options)
        .map_err(invalid)?;
    if !file.is_file()
        || file.encrypted()
        || file.name().map_err(invalid)? != path
        || !matches!(
            file.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        )
    {
        return Err(invalid(()));
    }
    let len = file.size();
    if len > limit as u64 {
        return fail("limit", if limit == MAX_DOCUMENT_DATA_BYTES {
            "Limit each payload and manifest to 64 KiB."
        } else {
            "Archive entry exceeds its size limit."
        });
    }
    let mut bytes = Vec::with_capacity(len as usize);
    // Read through EOF for zip's CRC check. Do not trust the advertised length alone.
    file.take(len + 1)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if bytes.len() as u64 != len {
        return Err(invalid(()));
    }
    Ok(bytes)
}

pub(super) fn unpack(encoded: &str, budget: &mut Budget) -> Result<(ResourceRef, Vec<Resource>)> {
    if encoded.len() > MAX_BUNDLE_BYTES.div_ceil(3) * 4 {
        return fail("limit", "Limit bundle bytes to 128 KiB.");
    }
    let bytes = STANDARD.decode(encoded).map_err(invalid)?;
    if bytes.len() > MAX_BUNDLE_BYTES {
        return fail("limit", "Limit bundle bytes to 128 KiB.");
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).map_err(invalid)?;
    let total = archive.decompressed_size().ok_or_else(|| invalid(()))?;
    if total > MAX_BUNDLE_BYTES as u128 || archive.len() > MAX_RESOURCES + 1 {
        return fail(
            "limit",
            "Limit expanded bundles to 128 KiB and 128 resources.",
        );
    }
    if archive.offset() != 0
        || archive.has_duplicate_names()
        || archive.has_overlapping_entries().map_err(invalid)?
    {
        return Err(invalid(()));
    }
    budget.archive(total as usize)?;
    let manifest: Manifest =
        serde_json::from_slice(&read(&mut archive, MANIFEST)?).map_err(invalid)?;
    if manifest.format != FORMAT || manifest.format_version != 1 {
        return fail(
            "bundle_version",
            "Expected a FORMO resource bundle, version 1.",
        );
    }
    if manifest.entries.is_empty() || manifest.entries.len() + 1 != archive.len() {
        return Err(invalid(()));
    }
    let mut items = Vec::with_capacity(manifest.entries.len());
    for (i, entry) in manifest.entries.into_iter().enumerate() {
        let path = name(i);
        if entry.payload != path {
            return Err(invalid(()));
        }
        let data_base64 = STANDARD.encode(read(&mut archive, &path)?);
        items.push(Resource {
            reference: entry.reference,
            dependencies: entry.dependencies,
            data_base64,
        });
    }
    Ok((manifest.root, items))
}

pub(super) fn pack(
    root: &ResourceRef,
    items: &[Resource],
    order: &[usize],
    budget: &mut Budget,
) -> Result<String> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut entries = Vec::with_capacity(order.len());
    let mut expanded = 0;
    for (i, &index) in order.iter().enumerate() {
        let x = &items[index];
        let path = name(i);
        let bytes = payload(&x.data_base64)?;
        expanded += bytes.len();
        archive.start_file(&path, options).map_err(invalid)?;
        archive.write_all(&bytes).map_err(invalid)?;
        entries.push(Entry {
            reference: x.reference.clone(),
            payload: path,
            dependencies: x.dependencies.clone(),
        });
    }
    let json = serde_json::to_vec(&Manifest {
        format: FORMAT.to_owned(),
        format_version: 1,
        root: root.clone(),
        entries,
    })
    .map_err(invalid)?;
    expanded += json.len();
    if json.len() > MAX_DOCUMENT_DATA_BYTES || expanded > MAX_BUNDLE_BYTES {
        return fail("limit", "Bundle manifest or contents too large.");
    }
    budget.archive(expanded)?;
    archive.start_file(MANIFEST, options).map_err(invalid)?;
    archive.write_all(&json).map_err(invalid)?;
    let bytes = archive.finish().map_err(invalid)?.into_inner();
    if bytes.len() > MAX_BUNDLE_BYTES {
        return fail("limit", "Limit bundle bytes to 128 KiB.");
    }
    Ok(STANDARD.encode(bytes))
}
