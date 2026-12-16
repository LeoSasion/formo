# Portable resource bundles

Use the [Rust model commands](formo-api.md#插件资源库与资源包) for new
workbench, CLI, MCP and Rust plugin integrations. They support bounded version 1
`.iglib` archives, with dependency checks and rollback in the same transaction
as the geometry. Inspection accepts multi-owner packages. Installation requires
a single owner, including dependencies. See the [Rust example](formo-plugin-api.md#导入和导出标准层资源).

The provider calls below describe the existing experimental Python host.
Both hosts use the same portable container.

An `.iglib` file is a ZIP archive with:

```text
manifest.json
resources/0000.bin
resources/0001.bin
...
```

The core owns the container, stable references, dependency order and conflict
handling. Extensions still own each resource payload.

## Export

`export_bundle(..., include_dependencies=True)` exports the selected resource
and its complete dependency closure in dependency-first order.

## Import conflict policy

- `error`: stop on an existing ID with a different version.
- `skip`: preserve the local resource.
- `replace`: pass the incoming payload to the provider.

The same type, ID and explicit version are always skipped. Without a version,
use the chosen conflict policy.

The bundle has its own format version, independent from both the extension API
version and the version of an individual resource.
