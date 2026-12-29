//! Data pola: geometri, model, validasi, dan library template. Tidak bergantung pada UI.
mod basic_tee;
pub mod geometry;
mod legacy;
mod library;
mod model;
pub mod pdf;
pub mod recognition;
mod validate;

pub use basic_tee::{basic_tee_m, basic_tee_m_sewn};
pub use geometry::Point;
pub use legacy::LegacyTemplate;
pub use library::{Entry, Key, Library, Status};
pub use model::{
    ArtworkAsset, ArtworkInstance, HandleMode, NativePath, Notch, NotchKind, PanelGradient,
    PanelStyle, PathCommand, PdfImportRecord, Piece, PieceCategory, Template, Vertex,
};
pub use validate::{is_loadable, validate};
pub mod assembly;
pub mod sewing;
pub mod shapes;
