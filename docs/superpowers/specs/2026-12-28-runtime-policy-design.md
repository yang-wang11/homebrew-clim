# Unified runtime policy and install listing

## Approved intent

Use the same opt-in runtime policy for uv/Python and pnpm/Node. Tool upgrades
re-evaluate existing runtimes; configuration stores intent and receipts store the
actual selected identity. Add an install parameter displaying registered tools,
installation status and installed versions without installing anything.

## Approach

Keep existing absolute-path runtime strings fixed and omission unchanged. Add
`runtime: {policy: latest-compatible}` with optional absolute `candidates` paths.
Explicit candidates restrict discovery; otherwise inspect bounded PATH locations,
the backend's configured runtime and the current tool's runtime. Prefer newer
numeric releases, final over prerelease at the same release, then deterministic
path order. Do not maintain a list of supported Python/Node versions.

Planning captures and freezes at most eight candidate environments. The manager
is captured once under the preferred runtime, not eagerly executed under every
unselected lower runtime. Manager failures under attempted candidates remain fatal.
A preview reports candidates as untested and never installs dependencies. Real preparation
tries candidates sequentially in fresh isolated generations, within a shared
five-minute backend-execution budget. Only initial installer failures positively
classified as Python/wheel or Node-engine incompatibility permit another candidate;
network, access, unknown, build, integrity and export failures stop immediately.
Both bounded subprocess output streams are classified without exposing their
contents. Legacy and structured pnpm engine errors distinguish Node requirements
from manager requirements; a manager constraint never enables runtime retry.
The winning receipt records its actual runtime and inputs; only the coordinator
activates it. Configuration and shared runtime defaults never change automatically.

For unchanged updates, an existing verified installation can be reused only when
its runtime is the first candidate and all normal input checks match. If newer
candidates fail compatibility, a verified matching lower-candidate installation
can also be reused without reporting a new installation. New target versions are
always checked with the frozen candidates. Rollback keeps the retained receipt's
original runtime, not today's preferred candidate.

`clim install --list [id]` is a read-only listing mode, mutually exclusive with
`--all`; it works before initialization, never locks/repairs/persists state, and
does not contact registries or probe runtimes. Rows include ID, backend, requested
version, installed boolean/version, status and recorded runtime. Default rendering
is a table; `--json` uses structured rows. Ordinary `list` output stays compatible.

## Constraints and limits

Retain macOS, Rust 1.94, ten shared tool workers, serial state publication, wheel-only
uv, exact pnpm build grants, bounded subprocess groups and safe static errors.
No new dependency, runtime download, automatic source build, real-HOME mutation,
release or push. Old runtime strings retain their serialized shape and receipt
digests; older clim cannot read the new policy mapping. Successful installation
and export verification do not prove every third-party command's behavior.

## Alternatives

Fixed paths alone cannot follow future runtime compatibility. Automatically rewriting
paths mixes intent with facts and loses user pins. Automatic downloads broaden the
scope and security boundary. The approved opt-in policy avoids these issues.
