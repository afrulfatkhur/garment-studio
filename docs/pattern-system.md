# Pattern System (Milestone 2)

## First vertical slice

The garment-pattern crate is UI-independent and stores template geometry in millimetres. It introduces versioned PatternTemplate and PatternPiece models, outline validation, bounds and polygon area calculations, plus the initial Basic T-Shirt Size M catalog item.

## Important limitation

The included Basic T-Shirt M is a draft block/polygon for software integration only. It is not a production-ready sewing pattern: seam curves, seam allowance, neckline shaping, notches, grain lines, grading and fit validation are not yet implemented.

## Next implementation steps

1. Render these outlines in an egui 2D pattern viewer with pan/zoom and piece selection.
2. Add admin-only editing and immutable published template versions.
3. Add project-level template references and migration before embedding pattern data in the .gstudio format.
4. Add artwork placement in a separate editor layer.
