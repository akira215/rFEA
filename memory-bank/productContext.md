# Product Context

## Why rFEA exists

Structural engineers doing preliminary design need frame/member models built and
checked in minutes, not hours. The reference tool (RDM7) is capable but dated:
modal workflows, non-discoverable menus, no scripting, Windows-only.

rFEA targets the gap between "hand calculation" and a full FEM suite:

- build a beam/frame model quickly through a friendly, minimalist GUI;
- drill down into detailed FEA only when the quick check is not enough.

## Problems solved

| Problem | rFEA answer |
|---|---|
| Slow model entry in classic FEA tools | Minimalist GUI + direct 3D manipulation |
| Repetitive work redone by hand | Every action is a command -> scriptable, replayable |
| Closed ecosystems, per-seat cost | GPL-3.0, open source only, Windows/Linux/macOS |
| Tool cannot be extended by users | Documented plugin interface (Python first, native modules later) |
| Desktop apps burn CPU/GPU when idle | Reactive low-power event loop (~0% when idle) |

## Target user experience

- First run: empty 3D viewport, orbit/pan/zoom usable immediately, nothing blocking.
- Model entry: pick a node/member/support in the viewport *or* type its command in the CLI.
- Transparency: the GUI holds no hidden state; the visible command log is the truth.
- Escape hatch: anything done by clicking can be reproduced as text and pasted into a script.
- Localized interface (English, French) while the command language stays English, so a script is
  portable across every UI language.

## Non-goals (for now)

- Not certification-grade: no nonlinear/contact/dynamics fidelity claims.
- No cloud service, no licensing server, no closed-source dependency.
- No audio and no physics/collision engine in the desktop shell.

## Success criteria

1. A user can create, solve and inspect a simple beam case without reading docs.
2. Every GUI interaction has an equivalent CLI command with identical effect.
3. Idle app sits at ~0% CPU/GPU; interaction redraws only what changed.
4. A third party can ship a working plugin from the documented example alone.
