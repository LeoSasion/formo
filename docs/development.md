# Developing FORMO

The [contribution guide](locales/en/CONTRIBUTING.md) covers setup, examples, tests and review. [简体中文](../CONTRIBUTING.md) is also available.

| Goal | Guide |
|---|---|
| Run the native CLI | [Create a wall and inspect it](locales/en/README.md#build-and-inspect-a-wall) |
| Write a Rust plugin | [Build and preview a tool](locales/en/CONTRIBUTING.md#writing-a-plugin) · [SDK contract](formo-plugin-api.md) |
| Work on geometry or transactions | [Architecture](architecture.md) · [Model API](formo-api.md) · [Behavior contracts](../rust/RULES.md) |
| Run the standalone Windows preview | [Build without Python](locales/en/CONTRIBUTING.md#standalone-desktop-build) · [Try the four-wall sample](locales/en/rust-standalone.md#run-the-standalone-desktop) · [Verify a local ZIP](locales/en/rust-standalone.md#verify-a-standalone-candidate) |
| Run the desktop in service mode or use Web | [Set up the document service](locales/en/CONTRIBUTING.md#document-service) · [Build the client](../rust/formo_workbench/README.md) |
| Find a feature of the original Qt desktop | [Qt features](locales/en/README.md#qt-features) · [Bundled extensions](plugins.md) |
| Run checks | [Tests and CI](locales/en/CONTRIBUTING.md#tests-and-ci) · [Interactive testing](../AGENTS.md#interactive-testing) |

See the [Rust migration roadmap](workbench-rust-migration.md) for priorities and the [reuse catalog](rust-open-source-reuse.md) for implementation choices.
