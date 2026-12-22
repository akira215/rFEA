# Materials

A **material** is what the members of a group are made of. It carries nine characteristics
and the standard it refers to, it lives in the project document once saved, and it is chosen
by a group (`model group material <group> <material|none>`).

## The nine characteristics

| Characteristic | Command token | Unit the user types | Stored as |
|---|---|---|---|
| Yield strength | `yield` | MPa | Pa |
| Tensile (ultimate) strength | `tensile` | MPa | Pa |
| Young's modulus | `young` | GPa | Pa |
| Poisson's ratio | `poisson` | - | - |
| Shear modulus | `shear` | GPa | Pa |
| Density | `density` | kg/m³ | kg/m³ |
| Thermal expansion coefficient | `expansion` | 1e-6/K | 1/K |
| Thermal conductivity | `conductivity` | W/(m·K) | W/(m·K) |
| Specific heat capacity | `specific-heat` | J/(kg·K) | J/(kg·K) |

The model stores SI and the project document writes SI; the engineering units above are what
the `Materials` tab, the `material set` command and the library files use. A material must
hold finite values, a positive Young's modulus, shear modulus, density and specific heat,
non-negative yield strength, tensile strength and conductivity, and a Poisson's ratio strictly
between `-1` and `0.5` (`material save` refuses anything else with the rule it broke). Both
strengths may be left at zero when a grade does not state them.

## The `Materials` tab of the tool sidedock

The tab holds two collapsible frames:

- **Material Loading** - five icon-only controls:
  - *Load from the default library* -> `material library default`
  - *Load from the user library* -> `material library user`
  - *Create a custom material* -> `material custom`
  - *Save for the project* -> `material save` (inert while no material is being edited)
  - *Save in the user library* -> `material user save` (inert while no material is being edited)
- **Material Characteristics** - the name, the standard and the nine characteristics of the
  material being edited, every field editable. The characteristics are listed with **yield
  strength first, then the tensile strength**, then the elastic, mass and thermal constants
  (the order of the table below). A field commits one line when its edit ends:
  `material set <field> <value>`, `material name "<name>"` or `material standard "<text>"`.
  The frame **opens by itself whenever the tab is given a material** - a `material load`,
  `material custom`, `material edit` or `material add` (a row click in the library dialog or
  in the `Materials` sheet) - and each of those also brings the `Materials` tab to the front,
  so the characteristics of the material just loaded are on screen at once. It can be
  collapsed again like any frame; it stays collapsed until the next material arrives. The
  frame is empty while no material is being edited.

A material is edited as a **draft**: `material custom`, `material load`, `material edit` and
`material add` give the tab one, the fields change it, and `material save` stores it in the
project. The moment the draft differs from the record it was taken from it is **unsaved**, and
the commands that would leave it - another tab of the tool sidedock (`sidebar tab …`,
`sidebar hide`) or another material (`material edit`, `material load`, `material custom`,
`material add`) - are held back: the **Unsaved material** dialog asks `Save` / `Discard` /
`Cancel` (`material unsaved save|discard|cancel`). `Save` stores the draft and then performs
the action that was holding; `Discard` drops the draft and performs it; `Cancel` leaves
everything as it was. `material user save` does not clear the unsaved state - the project
still does not have the material.

## The `Materials` sheet of the properties panel

The fifth tab of the properties panel lists every material of the project in six columns:
name, standard, yield strength (`fy` MPa), tensile strength (`fu` MPa), density (`ρ` kg/m3) and
Young's modulus (`E` GPa) - in that order - with a `×` that deletes a material no group uses.
The row under the pointer is highlighted, and a click on a row opens the material in the
`Materials` tab of the tool sidedock (`material edit <id>`).

## The libraries

rFEA reads two material libraries, both in the same TOML format (`version = 1`, one
`[[materials]]` table per entry):

- the **default library**, shipped with the software in `res/materials/default.toml`. It is
  **read-only**: the application reads it and never writes it, and there is no command that
  saves or deletes an entry of it;
- the **user library**, the user's own editable file `user_settings/materials.toml` beside
  `current.toml` (created on the first save). Save into it with `material user save`,
  `material user export <id>` or the tray icon of the `Material Loading` frame; list it with
  `material user list`, remove an entry with `material user delete "<name>"`.

Both are read at startup and re-read by the dispatcher after every write; listing them
(`material default list`, `material user list`) is a command over memory.

`material library [default|user]` opens the **Material library** dialog: a table with one
column per characteristic - name, standard, then **yield strength and tensile strength first**
and the remaining seven characteristics (each with its engineering unit), the same order as
the `Material Characteristics` frame. A **filter field sits under every header** - typing in
one narrows the rows to those whose cell contains the text, ignoring case, live on every pass -
and a **click on a header sorts its column** (ascending first, a second click the other way
round, the sorted header carrying `▲`/`▼`; numbers sort by value). The row under the pointer
is highlighted.

A **click on a row adds that entry to the project**: `material add default|user "<name>"`
stores it as a material of the project under a fresh id, the name made unique in the model,
so the groups can name it at once (`model group material`) - one undo entry, and the dialog
closes. The added record is also what the `Materials` tab shows from then on: the
`Material Characteristics` frame opens with the entry's values (an add over an unsaved draft
asks `Save` / `Discard` / `Cancel` first). `material load` is the other way into a material:
it puts the entry into the `Materials` tab as a draft you can adjust before `material save`
stores it. On the user library the last column carries a `×` that deletes the entry
(`material user delete`); the default library is read-only and has none.

### The file format

```toml
# rFEA material library - see docs/materials.md
version = 1

[[materials]]
name = "S235"
standard = "EN 10025-2"
young = 210.0         # GPa
poisson = 0.3         # -
shear = 81.0          # GPa
density = 7850.0      # kg/m3
expansion = 12.0      # 1e-6/K
yield = 235.0         # MPa
tensile = 360.0       # MPa
conductivity = 50.0   # W/(m*K)
specific-heat = 450.0 # J/(kg*K)
```

`standard` is optional (a material without one is listed and loaded as it is). Names must be
unique in a file; a newer `version`, an entry without a name or an entry whose characteristics
do not describe a usable material is reported and the file is skipped - so a typo in a
hand-edited file is caught once, when the library is read, instead of failing a load later.

### Writing your own library

Create `user_settings/materials.toml` (or save one material from the application and edit the
file it wrote), in the format above, then refresh with `material library user`. The
application never rewrites the default library, so your own grades and manufacturer data
live beside the settings and survive an update.

### The default library

| Name | Standard | Yield strength | Tensile strength | Young's modulus |
|---|---|---|---|---|
| S235 | EN 10025-2 | 235 MPa | 360 MPa | 210 GPa |
| S275 | EN 10025-2 | 275 MPa | 430 MPa | 210 GPa |
| S355 | EN 10025-2 | 355 MPa | 510 MPa | 210 GPa |
| S420 | EN 10025-3 | 420 MPa | 520 MPa | 210 GPa |
| S460 | EN 10025-3 | 460 MPa | 540 MPa | 210 GPa |
| A572 Gr 42 | ASTM A572/A572M | 290 MPa | 415 MPa | 200 GPa |
| A572 Gr 50 | ASTM A572/A572M | 345 MPa | 450 MPa | 200 GPa |
| A572 Gr 55 | ASTM A572/A572M | 380 MPa | 485 MPa | 200 GPa |
| A572 Gr 60 | ASTM A572/A572M | 415 MPa | 520 MPa | 200 GPa |
| A572 Gr 65 | ASTM A572/A572M | 450 MPa | 550 MPa | 200 GPa |

Every steel entry carries Poisson's ratio `0.3`, shear modulus `81 GPa` (`77.2 GPa` for the
ASTM grades), density `7850 kg/m3`, thermal expansion `12 1e-6/K`, thermal conductivity
`50 W/(m*K)` and specific heat `450 J/(kg*K)`. The values are nominal textbook values for
preliminary design; check them against the design code of your project.

## Commands

Every action of the tab and of the sheet is a command - see [`commands.md`](commands.md) and
the [`material`](commands.md#material) section: `material list`, `material properties <id>`,
`material edit <id>`, `material add <default|user> "<name>"`, `material rename <id> <name>`,
`material delete <id>`, `material custom`, `material load <default|user> "<name>"`, `material
library [default|user]`, `material default list`, `material user list|save|delete|export`,
`material save [<name>]`, `material name`, `material standard`, `material set`, `material
unsaved save|discard|cancel`, and `model group material <id> <material|none>`.

