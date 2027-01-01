<p align="center">
  <a href="https://oneiron.dev/">
    <picture>
      <source media="(prefers-color-scheme: dark) and (prefers-reduced-motion: reduce)" srcset="docs/assets/teapot-night.webp">
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/teapot-day.webp">
      <source media="(prefers-color-scheme: dark)" srcset="docs/assets/teapot-night.svg">
      <img src="docs/assets/teapot-day.svg" width="100%" alt="Oneiron. A home for your agents. Two friends share tea at the door of a strawberry teapot cottage.">
    </picture>
  </a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#connect-an-agent">Connect an agent</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#federation">Federation</a> ·
  <a href="#repository-layout">Repository layout</a>
</p>

## What Oneiron is

Oneiron is a local-first workspace where people and AI agents work together. The engine is written in Rust.

Imagine you’re planning a tea party. You ask one agent to draw the invitation and another to check the guest list.
A friend reviews the draft. When you’re setting the table, an agent can find the message from weeks ago where Yuki
told you she made the blue cup with the daisy.

- **Project rooms.** People and agents can follow a [conversation](packs/pack-room-participation/PACK.md), [assign tasks](packs/pack-tasks/PACK.md) and review the results.
- **Shared documents.** [Propose an edit](packs/pack-document-editing/PACK.md) and merge it with changes others have made in the meantime.
- **Shared memory.** Your local vault keeps conversations, notes and the sources behind decisions. Each agent can recall what it has permission to read.
- **Permissions.** A Grant says what an agent may do and where. A Check-in can pause an action for your approval.
- **Packs.** Add actions such as `notes.create` and make them available to agents through the Model Context Protocol (MCP).

## Federation

People can work together in one vault. We’re building federation for people who keep separate vaults and want to share a particular project.

The [core](core/core-decls/src/grant/pact.rs) defines what both owners agree to share and whether guests can read or propose changes.
The [federation pack](packs/pack-vault-federation/PACK.md) currently prepares invitations locally. Sending an invitation and activating access across vaults are still in development.

## Architecture

The host handles connections. The Gate decides whether a call can proceed.
Only the Gate holds the store’s write handle, even when the code handling a call comes from a pack.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/architecture-stack-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/architecture-stack-light.svg">
  <img src="docs/assets/architecture-stack-light.svg" width="100%" alt="People and agents reach the Rust core through hosts. The core groups storage, memory, permissions and runtime services. Leaves and components supply specialized code.">
</picture>

[Home](hosts/home/) serves the vault. Its local socket is called the **door**.
MCP can run over standard input and output or an optional loopback HTTP listener.
The [base host](hosts/node/) also handles WebSocket connections.

Home [links packs](hosts/home/src/linked.rs) at build time. A vault has to install a pack
before its verbs become available. [Hubs](packs/pack-hubs/) supply bundles pinned by
content hash, not permission to run them. [Code Mode](components/code-run-quickjs/)
runs JavaScript or TypeScript in a fresh QuickJS sandbox. An [Organ](core/core-pack/src/organ.rs)
is a pack body that runs in a separate process.

## How the Gate handles a call

Consider `notes.create`, the verb for adding a note to the vault.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/turn-gate-memory-flow-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/turn-gate-memory-flow-light.svg">
  <img src="docs/assets/turn-gate-memory-flow-light.svg" width="100%" alt="The Gate checks the caller and may ask for approval. The notes pack proposes a batch. The Gate rechecks it before committing the change and its signed receipt together.">
</picture>

- **Without the required Grant**, the [Gate](core/core-gate/src/call.rs) refuses the action. A Check-in cannot supply missing permission.
- **With permission**, the [notes pack](packs/pack-notes/) sees only the caller’s allowed view. It returns proposed changes.
- **At commit**, the Gate checks the latest state. The note and its [signed receipt](core/core-gate/src/commit.rs) land together or not at all. A plain read leaves no receipt.

## Repository layout

| Path | What lives here |
| --- | --- |
| [core/](core/) | 25 crates, including the Gate, vault, store and memory indexes. |
| [leaves/](leaves/) | 6 crates for [cryptography](leaves/leaf-crypto/) (including post-quantum algorithms), device keys, language, time and compute. |
| [hosts/](hosts/) | 7 crates for programs, transports and host services. |
| [packs/](packs/) | 42 `pack-*` crates and 23 `forms-*` crates for shared types. |
| [kits/](kits/) | 2 integration kits: [Claude](kits/claude/) and [resident](kits/resident/). |
| [proofs/](proofs/) | 7 crates for test harnesses, clients and the store pilot. |
| [components/](components/) | 3 components: QuickJS, CUDA kernels and `neon-decode`. |
| [contracts/](contracts/) | [TypeScript SDK declarations](contracts/sdk/oneiron.d.ts) for pack verbs and Code Mode. |
| [import/](import/) | A reader for older vault archives. |
| [docs/](docs/) | [Operations guides](docs/ops/) for connecting agents and defining residents. |
| [tools/](tools/) | [Workspace checks](tools/README.md), test selection and build measurements. |

For a tour of recall, start with the [word, vector and graph indexes](core/core-memory/src/index/).
Memory filters by scope before scoring. The [recall pack](packs/pack-recall-ranking/)
ranks the results. The [consolidation pack](packs/pack-memory-consolidation/)
decides how new evidence changes a claim.

## Quick Start

Use a Unix environment with a native build toolchain and **Rust 1.96.1**
([toolchain pin](rust-toolchain.toml), [workspace manifest](Cargo.toml)).
From the repository root, check one client and run its library tests. No vault is needed.

```sh
cargo check -p host-door-client
cargo test -p host-door-client --lib
```

### Choose a host

The host builds pull in more dependencies. Pick the target you need:

```sh
# Base host, without linked packs
cargo check -p host-node --bin host-node

# Home: print the build stamp
cargo run -p host-home --bin oneiron \
  -- built-from
```

[`host-mcp`](hosts/mcp/src/lib.rs) and [`host-door-client`](hosts/door-client/src/lib.rs)
are libraries, not executables. The `oneiron` binary provides the `mcp` subcommand.

### Connect an agent

For an existing vault, follow [Attach an agent](docs/ops/attach.md) to enroll the agent’s
key and set up a separate socket with `--seats`. With `oneiron` on your path, configure
your MCP client to launch it like this, replacing both paths:

```sh
oneiron --as /path/to/agent-keys mcp \
  --door /path/to/seat-socket
```

**Keep the owner’s keys and socket private.**
Code Mode is the default way an agent works: with `codemode` installed and `codemode.execute` granted, the server lists
`execute`, `resume` and `help`. To list some granted verbs as flat tools beside them, append `--tools notes` (at most 64
granted verbs; `--full` is rejected): the list never hides Code Mode. A seat without Code Mode gets `call` and `help`.

For an agent defined inside the vault, see [resident definitions](docs/ops/definition-resident.md)
and [fork templates](docs/ops/fork-templates.md).

## Project status

**Pre-release.** Commands and storage formats can change. Use a disposable vault for
experiments and keep your recovery kit separate from the vault.

[Tea at Oneiron](https://oneiron.dev/)
