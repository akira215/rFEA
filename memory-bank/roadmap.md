# Roadmap - step by step development strategy

As the project is complex and long, the development should be carried out step by step. This present
file describe this process, it should be updated to reflect the current status of the project, 
in particular the implemented items should be removed and chapter numbering rearranged.

---

## 1. Running a RUST 3D engine

Getting the 3D engine run in the application window, with some kind of neutral background. Background to be adjustable per user settings. 
The rotation, translation and zoom should work (mouse and keyboard)
A coloredv 3D axis (Axis tripod) shall be present and animated 

## 2. Creating identity

Put icons and logo.
Find a name for the application

## 3. Constructing geometry

User should be able to place nodes and beams, as per RDM7. think on how simplify the user input to build simple geometry
User should be also able to save the geometry
User should be able to load external files:
  - dxf
  - dwg if no licensing issue
  - csv for point files
  - iges

Add function to edit geometry
 - add points
 - insert points on line
 - create line by point + angle, .....
 - delete line, delete point, ....

Selecting units for the geometry should be developped here


## 4. Inertias

User should be able to select lines to affect inertia
on right click, change any member inertia
Property window to describe each member
database of inertia, may be capacity to read directly from table (direclty from internet ?)
Parametric, variable or custom (find ways for custom to be user friendly)
Rotating inertia,....

## 5. Other properties
Material, density, add custom properties for members


## 6. Supports / boundary  condition
• Support: The standard term in structural engineering software (like SAP2000, ETABS, STAAD.Pro, and Robot Structural Analysis). It defines how the structure is held by the ground or foundation.
• Restraint: Used when defining which specific Degrees of Freedom (DOF) are blocked at a node (e.g., blocking translation in X, Y, Z or rotation around X, Y, Z).
• Boundary Condition (BC): The mathematical term used in general FEA solvers (like CalculiX, Elmer, ANSYS, or Abaqus) to apply displacement limits to nodes, edges, or surfaces.
• Fixed Support / Encastre: A support type that blocks all translation and all rotation (all 6 degrees of freedom).
• Pinned Support: A support that blocks all translation (movement) but allows free rotation.
• Roller Support: A support that blocks vertical displacement (bearing) while allowing horizontal sliding and rotation.
• Spring Support / Elastic Support: Used when the bearing point does not completely block displacement, instead resisting movement based on a defined stiffness (common for soil foundations or elastomeric bearings).

## 7. Loads and loads combo
Unit choice
Add pressure
add name for the load case

## 8. Relaxations
clearly select the axis

## 9. Saving
Saving and printing the model
opening new model

## 10. Display
Work on display, hidding
Properties, display node num, beam num, 

Mesh, inertia toggle hidding and visibility
local coordinate system
adaptatif font size on 3d view
center, autocenter, ...

## 11. Compute

Using calculix or a custom FEM engine,
Simplify by beam, select beam, heatmap
Modal analysis
bucking

## 12. results viewer and analysis

view simplify for stress, displacement.
detail view on each beam, separating stress view, etc...
Check buckling or instabilities
Export result in whatever format

## 13. Code and standard integration
With partial coeff, material,....

## 14. Plugin interface
For reinforced concrete....

## 15. Plate and local analysis
developp local and plate analysis

## 16. Assemblies
Welding bolting, following codes

---
