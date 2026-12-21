// SPDX-License-Identifier: GPL-3.0-or-later
mod guest;
mod output;
mod session;
mod workbench;

use formo_api::{Failure, Outcome, MAX_REQUEST_BYTES};
use formo_core::model::{Access, Document, MAX_NATIVE_FILE_BYTES};
use formo_plugin_host::Entry;
use output::write_new;
use serde_json::{json, Value};
use session::{Save, Session};
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str =
    "formo run [recipe.json|input.iglib|-] [--output new.fm|new.step|new.png|new.iglib] [--open input.fm | --workbench]
formo stdio [--open input.fm | --workbench]                  one model request per line
formo mcp [--allow-modeling] [--open input.fm] [--allow-save --output new.fm]
formo mcp --workbench [--allow-modeling] [--allow-save]
  Subscribe to formo://model/revision for coalesced revision hints.
  JSON-RPC over stdio, read-only by default. Local save creates one new .fm
  at the specified path. A bound save requests the workbench's current file.
formo schema [--compact | --op step | --command id.name]
  List typed model commands, or show one complete operation or tool.
  With --compact, mcp and schema show a short directory. In MCP call
  formo_describe with op or command for the full definition.
formo --version                            show the standalone product version
formo --licenses                           display bundled license notices
Repeat --plugin path.wasm for up to 16 Rust plugins (8 MiB each, 32 MiB total,
1 MiB of manifests). Use --command id.name with run, stdio or schema.
A new .step or .stp file requires a final export_step operation.
A new .png file requires a final render, render_selection or render_assembly operation.
A .iglib input runs a read-only inspection. To write a new .iglib,
end a model recipe with export_resource_bundle.
--open reads native snapshots or losslessly supported workbench JSON (64 MiB).
It never overwrites the input.
For a single remove_objects batch, repeat --allow-remove ID once per object
on local --open. The set and opening revision must match exactly. MCP additionally
requires --allow-modeling. This grant never applies to plugin commands.
The default document is new and in memory. Use --workbench for the explicitly
enabled local workbench connection. No Python runtime is needed for local files.";

fn read_snapshot(path: &Path) -> Result<Document, &'static str> {
    let file = File::open(path).map_err(|_| "Cannot open the document.")?;
    let meta = file
        .metadata()
        .map_err(|_| "Cannot inspect the document.")?;
    if !meta.is_file() || meta.len() > MAX_NATIVE_FILE_BYTES as u64 {
        return Err("Use a supported FORMO file up to 64 MiB.");
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_NATIVE_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read the document.")?;
    Document::from_fm(&bytes).map_err(|error| match error.code.as_str() {
        "fm_size" => "The encoded native document exceeds 64 MiB.",
        _ => "Unsupported or damaged FORMO file. Open general documents in the workbench.",
    })
}

fn print_json(value: &Value) -> Result<(), &'static str> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{value}")
        .and_then(|_| stdout.flush())
        .map_err(|_| "Cannot write stdout.")
}

fn next_line(mut stdin: impl BufRead, line: &mut Vec<u8>) -> Result<bool, &'static str> {
    loop {
        line.clear();
        let n = (&mut stdin)
            .take((MAX_REQUEST_BYTES + 2) as u64)
            .read_until(b'\n', line)
            .map_err(|_| "Cannot read input.")?;
        if n == 0 {
            return Ok(false);
        }
        if n > MAX_REQUEST_BYTES && !line.ends_with(b"\n") {
            stdin.skip_until(b'\n').map_err(|_| "Cannot read input.")?;
        }
        // Count every byte of a truncated frame. Only one complete LF or
        // CRLF delimiter is outside the request limit, never a partial line.
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        if !line.is_empty() {
            return Ok(true);
        }
    }
}

fn stream(session: &mut Session, command: &str) -> Result<(), &'static str> {
    let mut stdin = io::stdin().lock();
    let mut line = Vec::new();
    while next_line(&mut stdin, &mut line)? {
        print_json(&json!(session.call(command, &line)))?;
    }
    Ok(())
}

fn command_name() -> &'static str {
    if std::env::args_os()
        .next()
        .as_deref()
        .and_then(|arg| Path::new(arg).file_stem())
        .is_some_and(|n| n.eq_ignore_ascii_case("formo-cli"))
    {
        "formo-cli"
    } else {
        "formo"
    }
}

fn run() -> Result<bool, &'static str> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    if mode == "--version" {
        println!(
            "FORMO {}",
            include_str!("../../standalone-version.txt").trim()
        );
        return Ok(true);
    }
    if mode == "--licenses" {
        print!("{}", formo_core::OPEN_SOURCE_NOTICES);
        return Ok(true);
    }
    if matches!(mode.as_str(), "" | "-h" | "--help" | "help") {
        println!(
            "{}",
            HELP.replace("formo ", &format!("{} ", command_name()))
        );
        return Ok(true);
    }
    if !matches!(mode.as_str(), "stdio" | "run" | "mcp" | "schema") {
        return Err("Expected run, stdio, mcp or schema. See formo --help.");
    }
    let rpc = mode == "mcp";
    let mut input = None;
    let mut open = None;
    let mut output = None;
    let mut plugins = Vec::new();
    let mut command = None;
    let mut op = None;
    let mut compact = false;
    let mut remote = false;
    let mut edit = !rpc;
    let mut allow_save = false;
    let mut removals = std::collections::BTreeSet::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--workbench" if mode != "schema" => remote = true,
            "--allow-modeling" if rpc => edit = true,
            "--allow-remove" if mode != "schema" => {
                let id = args.next().ok_or("Missing object ID.")?;
                if id.is_empty()
                    || id.len() > 256
                    || id.starts_with('-')
                    || id.starts_with("preview:")
                    || !removals.insert(id)
                    || removals.len() > formo_api::MAX_REMOVALS
                {
                    return Err("Supply at most 255 distinct IDs with --allow-remove.");
                }
            }
            "--allow-save" if rpc && !allow_save => allow_save = true,
            "--open" if open.is_none() && mode != "schema" => {
                open = Some(PathBuf::from(args.next().ok_or("Missing input document.")?))
            }
            "--plugin" => plugins.push(PathBuf::from(args.next().ok_or("Missing plugin file.")?)),
            "--compact" if !compact && (mode == "schema" || rpc) => compact = true,
            "--op" if op.is_none() && mode == "schema" => {
                op = Some(args.next().ok_or("Missing operation.")?)
            }
            "--command" if command.is_none() && !rpc => {
                command = Some(args.next().ok_or("Missing command.")?)
            }
            "--output" if output.is_none() && (mode == "run" || rpc) => {
                output = Some(PathBuf::from(args.next().ok_or("Missing output path.")?))
            }
            file if mode == "run" && input.is_none() && (file == "-" || !file.starts_with('-')) => {
                input = Some(arg)
            }
            _ => return Err("Unsupported argument. See formo --help."),
        }
    }
    if !removals.is_empty() && (open.is_none() || remote || !edit || command.is_some()) {
        return Err(
            "--allow-remove requires local --open, model writes and the built-in model command.",
        );
    }
    if remote && open.is_some() {
        return Err("Choose one document source.");
    }
    if output.is_some() && remote {
        return Err("Use workbench save for live documents.");
    }
    let save = if allow_save && remote {
        Save::Workbench
    } else if allow_save {
        let path = output
            .take()
            .filter(|p| {
                p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("fm"))
            })
            .ok_or("Local --allow-save requires --output new.fm.")?;
        Save::New(path)
    } else if rpc && output.is_some() {
        return Err("Local MCP output requires --allow-save.");
    } else {
        Save::Disabled
    };
    if mode == "schema"
        && [compact, op.is_some(), command.is_some()]
            .into_iter()
            .filter(|v| *v)
            .count()
            > 1
    {
        return Err("Choose one of --compact, --op or --command.");
    }
    let local = match open.as_deref() {
        Some(path) => Some(read_snapshot(path)?),
        None if remote => None,
        None => Some(Document::default()),
    };
    let mut session = Session {
        removal: session::RemovalGrant::new(local.as_ref(), removals),
        plugins: guest::load(&plugins)?,
        feed: Default::default(),
        compact,
        entry: if rpc { Entry::Mcp } else { Entry::Cli },
        fresh_run: mode == "run" && !remote,
        save,
        local,
        access: if edit { Access::OWNER } else { Access::READ },
    };
    if mode == "schema" {
        let selector = op
            .map(|op| json!({"op":op}))
            .or_else(|| command.map(|cmd| json!({"command":cmd})));
        let schema = match selector {
            Some(selector) => session
                .describe(&selector)
                .map_err(|_| "Unknown or unavailable operation or command.")?,
            None => session.directory(),
        };
        print_json(&schema)?;
        return Ok(true);
    }
    let command = command.as_deref().unwrap_or("formo_model");
    match mode.as_str() {
        "run" => {
            let reader: Box<dyn Read> = match input.as_deref() {
                Some("-") | None => Box::new(io::stdin()),
                Some(path) => Box::new(File::open(path).map_err(|_| "Cannot open recipe.")?),
            };
            let mut bytes = Vec::new();
            reader
                .take((MAX_REQUEST_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(|_| "Cannot read recipe.")?;
            if command == "formo_model"
                && input.as_deref().is_some_and(|s| {
                    Path::new(s)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("iglib"))
                })
            {
                use base64::{engine::general_purpose::STANDARD, Engine};
                if bytes.len() > formo_api::MAX_BUNDLE_BYTES {
                    return Err("Use a .iglib file up to 128 KiB.");
                }
                let mut request = formo_api::Request::new(formo_api::Action::Query);
                request.steps.push(formo_api::Step::InspectResourceBundle {
                    data_base64: STANDARD.encode(bytes),
                });
                bytes = serde_json::to_vec(&request).map_err(|_| "Cannot inspect bundle.")?;
            }
            let (action, reply) = if bytes.len() > MAX_REQUEST_BYTES {
                (
                    None,
                    session.failure(Failure::new("limit", "Recipe exceeds 1 MiB.")),
                )
            } else {
                session.invoke(command, &bytes)
            };
            let read_only_export = open.is_some() && action == Some(formo_api::Action::Query);
            if reply.ok {
                if let Some(path) = output.as_deref() {
                    let ext = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    match ext.as_str() {
                        "fm" | "igz" if reply.events.is_empty() => {
                            return Err("Only an applied batch produces a document.");
                        }
                        "fm" | "igz" => {
                            let doc = session.local.as_ref().ok_or("No local document.")?;
                            output::model(path, doc, MAX_NATIVE_FILE_BYTES)
                                .map_err(output::message)?;
                        }
                        "step" | "stp" => {
                            if reply.events.is_empty() && !read_only_export {
                                return Err("Use an applied batch or a query on an open document.");
                            }
                            let Some(Outcome::StepFile { text, .. }) = reply.results.last() else {
                                return Err(
                                    "End the recipe with export_step to write a STEP file.",
                                );
                            };
                            write_new(path, text.as_bytes())?;
                        }
                        "iglib" => {
                            use base64::{engine::general_purpose::STANDARD, Engine};
                            let Some(Outcome::ResourceBundle { data_base64, .. }) =
                                reply.results.last()
                            else {
                                return Err("End the recipe with export_resource_bundle to write an .iglib file.");
                            };
                            let bytes = STANDARD
                                .decode(data_base64)
                                .map_err(|_| "Invalid bundle encoding.")?;
                            write_new(path, &bytes)?;
                        }
                        "png" => {
                            use base64::{engine::general_purpose::STANDARD, Engine};
                            let Some(
                                Outcome::Render { png_base64, .. }
                                | Outcome::RenderSelection { png_base64, .. },
                            ) = reply.results.last()
                            else {
                                return Err("End the recipe with render, render_selection or render_assembly to write a PNG.");
                            };
                            let image = STANDARD
                                .decode(png_base64)
                                .map_err(|_| "Invalid PNG encoding.")?;
                            write_new(path, &image)?;
                        }
                        _ => {
                            return Err("Choose a new .fm, .igz, .step, .stp, .iglib or .png file.")
                        }
                    }
                }
            }
            print_json(&json!(reply))?;
            return Ok(reply.ok);
        }
        "mcp" => session.serve()?,
        _ => stream(&mut session, command)?,
    }
    Ok(true)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            let name = command_name();
            let message = message.replace("formo --help", &format!("{name} --help"));
            eprintln!("{name}: {message}");
            ExitCode::from(2)
        }
    }
}
