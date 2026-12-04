# AGENTS.md

Read [README.md](README.md) for the service layout and requirements.

## Architecture

- Application code implements use cases by using domain code and infrastructure
  implementations.
- Domain code owns business concepts and rules.
- Infrastructure code implements access to databases, external services, storage,
  and other technical capabilities used by the application.
- UI is an entry point into the application: HTTP, CLI, or another interface.
  It translates input into application calls and maps their results into output.
  Keep use-case orchestration in application code and business rules in domain
  code.

## Building and returning values

- Separate constructing or computing a returned value from returning it. Build
  structs, domain enum values, collections, formatted strings and transformed
  results in descriptively named locals, then return those locals.
- Simple wrappers such as `Ok(value)`, `Err(error)` and `Some(value)` may remain
  inline when their payload is already a local or a simple value. Simple getters,
  literals, constants, unit, `None` and direct delegation may also remain inline.
- Apply this to tail expressions, early returns and closures. Keep simple
  iterator transformations in one chain and bind the completed result.
- Prefer names describing the value, such as `command`, `events`, `response` or
  `router`. Do not add explicit `return` statements merely to follow this rule.
- Leave one empty line before returning a value when another statement precedes
  it in the same block. This applies to explicit `return` statements and implicit
  tail returns, including early-return branches and closures. Keep single-expression
  bodies compact; do not add an empty line immediately after an opening brace.
- Allow `clippy::let_and_return` at crate entry points to support this style.

## v2 code style

- Place submodule declarations (`mod xyz;`) at the top of the file, after
  module documentation and before production imports.
- In `src/v2`, import functions, types and macros with `use` instead of using
  module-qualified paths inline. Use descriptive import aliases when names
  collide. Keep associated calls and enum variants qualified by their type
  (for example, `Uuid::now_v7()` and `SourceType::GraphQl`).
- Keep test-only imports inside the test module. For tests in the same module
  as production code, place their imports just above the first test.
- Follow the repository's [Rust formatting and readability guidance](../../AGENTS.md#rust-formatting-and-readability).


❓ ❔ ✅ ❌ ⚠️ 🔥 🚀 😀 📋

