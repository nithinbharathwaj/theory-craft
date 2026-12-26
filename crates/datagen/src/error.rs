//! The crate's error type.

use std::io;

use tc_core::canon::TypedPath;
use tc_data::{FileName, PatternList};

/// Why the data directory could not be generated from a dump, or the class art from the texture
/// array.
///
/// A problem in an input file is named by its path, relative to the data dump directory, or for
/// the parser dump `dump_parser/` and its path there, or for the L1 parse corpus
/// `gen_l1/parse.jsonl`; the one-based line; and, for a mod, its typed path in the line. No
/// variant carries input text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A dump file could not be read.
    #[error("reading dump file {path}")]
    Read {
        /// The file, relative to the dump directory.
        path: String,
        /// Why reading failed.
        #[source]
        source: io::Error,
    },
    /// A dump manifest is not JSON of its shape.
    #[error("dump manifest {path} does not parse (line {line}, column {column})")]
    ManifestSyntax {
        /// The manifest.
        path: String,
        /// One-based line of the problem.
        line: usize,
        /// One-based column of the problem.
        column: usize,
    },
    /// A dump manifest is not of its schema: `dump-data-manifest.v0` for the data dump,
    /// `dump-parser-manifest.v0` for the parser dump.
    #[error("dump manifest {path} has an unknown schema")]
    Schema {
        /// The manifest.
        path: String,
    },
    /// The dump is of another passive tree version than the pin.
    #[error("dump tree version {dump} is not the pinned {pinned}")]
    TreeVersion {
        /// The dump's tree version.
        dump: String,
        /// The pin's tree version.
        pinned: String,
    },
    /// The pinned commit is not at least 8 lowercase hex digits.
    #[error("pinned PoB commit is not a hex commit id")]
    Commit,
    /// The dump manifest lists a file that is no data file.
    #[error("dump file {path} is not a data file")]
    UnknownFile {
        /// The file, relative to the dump directory.
        path: String,
    },
    /// The dumps have no file for a data file, or several for one other than the nodes.
    #[error("the dump has {found} file(s) for {file}")]
    FileCount {
        /// The data file.
        file: FileName,
        /// How many files the dump has for it.
        found: usize,
    },
    /// A dump file holds another number of records than its manifest lists.
    #[error("dump file {path} has {found} records; its manifest lists {listed}")]
    Records {
        /// The file, relative to the dump directory.
        path: String,
        /// Records in the file.
        found: usize,
        /// Records in the dump manifest.
        listed: usize,
    },
    /// A dump line is not a canon document.
    #[error("{path}:{line} is not canon")]
    NotCanon {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
        /// The decoder's error.
        #[source]
        source: tc_core::Error,
    },
    /// A dump line decodes but is not in canonical form, so its bytes cannot be kept.
    #[error("{path}:{line} is not in canonical form")]
    NotCanonical {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
    },
    /// A table at a mod path is not a valid mod.
    #[error("{path}:{line} {at}: invalid mod")]
    InvalidMod {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
        /// The mod's typed path in the line.
        at: TypedPath,
        /// The model's error.
        #[source]
        source: tc_core::Error,
    },
    /// A mod converts to the model and back to other bytes (design note 0001 §6).
    #[error("{path}:{line} {at}: mod does not round-trip byte-identically")]
    ModBytesDiffer {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
        /// The mod's typed path in the line.
        at: TypedPath,
    },
    /// A tag of a mod, at any depth, falls back to its raw table because a field does not fit
    /// its typed shape (design note 0001 §6).
    #[error("{path}:{line} {at}: tag falls back on field {field}")]
    UnexpectedShape {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
        /// The tag's typed path in the line.
        at: TypedPath,
        /// The field that does not fit, a PoB tag field name.
        field: Box<str>,
    },
    /// No mod was found at any mod path of the dump.
    #[error("the dump's mod paths match no mod")]
    NoMods,
    /// A path `tc-data` reads node mods from is not a mod path of the dump, so its mods would
    /// load unchecked.
    #[error("tc-data reads node mods at {glob}, which is not a mod path of the dump")]
    LoadedModPathMissing {
        /// The path.
        glob: String,
    },
    /// The dump manifest names mod paths for a group whose paths are `tc-data`'s.
    #[error("the dump manifest names mod paths for {group}, whose paths are tc-data's")]
    ModPathGroupReserved {
        /// The group.
        group: String,
    },
    /// A mod path of the dump manifest matches no mod.
    #[error("mod path {glob} of {group} matches no mod")]
    UnusedModPath {
        /// The group of dump files the path applies to.
        group: String,
        /// The path.
        glob: String,
    },
    /// A function marker of the dump has the key of an earlier one.
    #[error("{path}:{line} repeats the key of an earlier function")]
    DuplicateFunction {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
    },
    /// The parser dump manifest does not list `patterns.jsonl`, `locals.json`, `globals.json`
    /// and `functions.jsonl`, in that order.
    #[error("the parser dump manifest does not list the parser dump's four files in order")]
    ParserFiles,
    /// A record of the parser dump breaks one of its rules.
    #[error("{path}:{line}: {problem}")]
    Parser {
        /// The file.
        path: String,
        /// One-based line.
        line: usize,
        /// The rule it breaks.
        problem: ParserProblem,
    },
    /// A pattern table has another number of entries than the parser dump manifest counts.
    #[error("{} has {found} entries; the parser dump manifest counts {listed}", list.pob_name())]
    ParserCount {
        /// The table.
        list: PatternList,
        /// Entries in `patterns.jsonl`.
        found: usize,
        /// Entries in the manifest.
        listed: usize,
    },
    /// A line of the L1 parse corpus is not an `l1-parse.v1` record.
    #[error("{path}:{line} is not an L1 parse record", path = crate::oracle::CORPUS)]
    CorpusSyntax {
        /// One-based line.
        line: usize,
        /// The parser's error.
        #[source]
        source: serde_json::Error,
    },
    /// The L1 parse corpus holds the mod line of an earlier record again.
    #[error("{path}:{line} repeats the mod line of an earlier record", path = crate::oracle::CORPUS)]
    DuplicateLine {
        /// One-based line.
        line: usize,
    },
    /// The generated directory does not load.
    #[error("generated data does not load")]
    Load(#[source] tc_data::Error),
    /// The texture array is not a valid zstd stream.
    #[error("decompressing the texture array")]
    Decompress(#[source] io::Error),
    /// A texture array's DDS header is not valid, or not the shape the caller pins.
    #[error("texture array field {field} is not as pinned")]
    TextureHeader {
        /// The header field, or `file length`.
        field: &'static str,
    },
    /// The texture array has no such layer.
    #[error("texture array has no layer {layer}")]
    Layer {
        /// The 0-based layer.
        layer: u32,
    },
    /// A focal point is outside the layer.
    #[error("focal point ({x}, {y}) is outside the layer")]
    Focus {
        /// Its x.
        x: u32,
        /// Its y.
        y: u32,
    },
    /// A card crop is not opaque: its focal point takes it outside the round illustration.
    #[error("the card crop around focal point ({x}, {y}) is not opaque")]
    CardNotOpaque {
        /// The focal point's x.
        x: u32,
        /// The focal point's y.
        y: u32,
    },
    /// The WebP encoder failed.
    #[error("encoding WebP")]
    Encode(#[source] image_webp::EncodingError),
    /// A WebP file does not decode.
    #[error("decoding WebP")]
    DecodeWebp(#[source] image_webp::DecodingError),
    /// A PNG file does not decode.
    #[error("decoding PNG")]
    DecodePng(#[source] image::ImageError),
    /// An image does not have the size its use needs.
    #[error("an image has the wrong size")]
    ImageSize,
    /// A generated image table is not of the shape the asset package reads.
    #[error("{file} is not of the shape the asset package reads")]
    Tables {
        /// The table file.
        file: &'static str,
        /// What does not match.
        #[source]
        source: serde_json::Error,
    },
    /// The tree's images are DDS texture arrays, which the asset package does not read.
    #[error("the passive tree's images are DDS arrays; the asset package reads WebP atlases")]
    DdsTree,
    /// A tree connector asset names other than one image.
    #[error("a tree connector asset names other than one image")]
    ConnectorFiles,
    /// An input of the asset package is absent.
    #[error("asset input {path} is missing")]
    MissingInput {
        /// Its path in the Path of Building checkout.
        path: String,
    },
    /// An input of the asset package does not decode, encode or fit its table.
    #[error("asset input {path}")]
    Input {
        /// Its path in the Path of Building checkout.
        path: String,
        /// What is wrong with it.
        #[source]
        source: Box<Error>,
    },
    /// A path cannot be stored in the asset package's archive.
    #[error("archive entry {name:?} is not a short, plain file name")]
    ArchiveName {
        /// The entry.
        name: String,
    },
    /// A generated Lua data file holds something other than literals.
    #[error("Lua data line {line}: {problem}")]
    Lua {
        /// One-based line of the problem.
        line: usize,
        /// What is wrong there.
        problem: &'static str,
    },
}

/// The rule of the parser dump a record breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParserProblem {
    /// The record does not have its file's shape, or names an unknown pattern table.
    #[error("record does not have the shape of its file")]
    Shape,
    /// The record is not above the previous one: patterns by table and then by bytes,
    /// functions by key.
    #[error("records are not ascending")]
    Order,
    /// A function marker is not keyed by its place.
    #[error("a function marker is not keyed by its place")]
    FunctionKey,
    /// A function of a pattern table is not defined in `Modules/ModParser.lua`.
    #[error("a pattern function is not defined in ModParser.lua")]
    FunctionSite,
    /// A function marker has no function record.
    #[error("a function marker has no function record")]
    NoFunctionRecord,
    /// A function record has no marker of its key and site.
    #[error("a function record has no marker")]
    NoMarker,
    /// The `data` fields read as dumped are not those `globals.json` holds.
    #[error("the dumped data fields are not those read")]
    Reads,
}
