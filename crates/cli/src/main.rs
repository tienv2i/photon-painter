use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use fw_cli::{next_req_id, print_ipc_response, print_json};
use fw_ipc::{IpcRequest, IpcResponse, send_once};
use fw_observe::{
    DebugRequest, GuiActionRequest, ResizeUnit, ScreenshotRequest, WindowControlAction,
    WindowControlRequest, WindowResizeRequest, read_log_entries,
};
use fw_protocol::{ClientKind, Envelope};
use fw_storage::{AppBranding, AppIdentity, AppPaths, Journal, Profile};
use painter_protocol::{
    APP_DISPLAY_NAME, APP_ENV_PREFIX, APP_ID_BASE, APP_SLUG, AppCommand, AppEvent, AppQuery,
    BlendMode, CoreAlignEdge, CoreBooleanPathOp, CoreChannelTarget, CoreDistributeMode,
    CoreEditFillKind, CoreFilterTarget, CoreStrokePosition, CoreTextAlign, CoreTransformMode,
    DocumentTransformOp, FilterSpec, GradientKind, GradientParams, GradientRepeat, GradientStop,
    LayerNodeKind, LayerStyleConfig, LiquifyOpKind, LiquifyStrokeSpec, PointerButton,
    ResampleFilter, RetouchBlurMode, RetouchDodgeMode, RetouchOpKind, RetouchToneRange,
    SelectionModifyOp, SelectionOp, ShapeKind, StrokePoint, ToolId,
};

#[derive(Parser)]
#[command(
    name = "photon-painter-ctl",
    about = "Automation-Agent-First CLI controller for Photon Painter (GUI & Headless)"
)]
struct Cli {
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    sandbox_dir: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
    #[arg(long)]
    pretty: bool,
    #[command(subcommand)]
    cmd: SubCmd,
}

#[derive(Subcommand)]
enum SubCmd {
    Status,
    State,
    Schema,
    Inspect,
    UiTree,
    Screenshot,
    GuiAction {
        /// Semantic target ID (e.g. `dialog.liquify`, `edit`, `view`, `crop`).
        target: String,
        /// Action name (e.g. `open`, `undo`, `copy`, `paste`, `fit`, `activate`).
        action: String,
    },
    Logs {
        #[arg(long, default_value_t = 50)]
        last: usize,
        #[arg(long)]
        request_id: Option<String>,
    },
    Journal {
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    Dispatch {
        /// JSON object representing an AppCommand (e.g. `{"cmd":"select_tool","tool":"pen"}`).
        json: String,
    },
    /// Execute a sequence of NDJSON `AppCommand` lines from `--file` (or `-` for stdin).
    Batch {
        #[arg(long, default_value = "-")]
        file: String,
    },
    /// Document lifecycle, file I/O, and canvas/image geometry commands.
    #[command(subcommand)]
    Doc(DocSubCmd),
    /// Layer creation, ordering, style, and compositing commands.
    #[command(subcommand)]
    Layer(LayerSubCmd),
    /// Tool, brush options, and foreground/background color commands.
    #[command(subcommand)]
    Tool(ToolSubCmd),
    /// Raster painting, flood-fill, and gradient commands.
    #[command(subcommand)]
    Paint(PaintSubCmd),
    /// Parametric shapes, Bézier paths, and vector inspection commands.
    #[command(subcommand)]
    Vector(VectorSubCmd),
    /// Selection creation, boolean modification, and selection info commands.
    #[command(subcommand)]
    Select(SelectSubCmd),
    /// Color adjustments and spatial filter commands.
    #[command(subcommand)]
    Filter(FilterSubCmd),
    /// Interactive floating Transform session (`begin`, `update`, `commit`, `cancel`).
    #[command(subcommand)]
    Transform(TransformSubCmd),
    /// Transactional Undo / Redo history commands.
    #[command(subcommand)]
    History(HistorySubCmd),
    /// Interactive pointer down/move/up/click/drag simulation in document coordinates.
    #[command(subcommand)]
    Input(InputSubCmd),
    /// Workspace chrome, dialog, and viewport navigation commands.
    #[command(subcommand)]
    Ui(UiSubCmd),
    /// Headless pixel and histogram inspection without requiring screenshots.
    #[command(subcommand)]
    Probe(ProbeSubCmd),
    Resize {
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
    },
    WakeUp,
    Restore,
    Quit,
}

#[derive(Subcommand)]
enum DocSubCmd {
    New {
        #[arg(long)]
        title: Option<String>,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long, default_value_t = 72)]
        dpi: u32,
        #[arg(long)]
        bg_hex: Option<String>,
    },
    Open {
        path: String,
    },
    Save {
        #[arg(long)]
        id: Option<u64>,
        #[arg(long)]
        path: Option<String>,
    },
    Export {
        path: String,
    },
    Close {
        id: u64,
    },
    Select {
        id: Option<u64>,
    },
    ResizeImage {
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
        #[arg(long, default_value = "bicubic")]
        filter: String,
    },
    ResizeCanvas {
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
        #[arg(long, default_value_t = 1)]
        anchor_x: u8,
        #[arg(long, default_value_t = 1)]
        anchor_y: u8,
    },
    Crop {
        #[arg(long)]
        x: i32,
        #[arg(long)]
        y: i32,
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
    },
    /// Manage an interactive Crop session (`begin`, `update`, `commit`, `cancel`).
    CropSession {
        #[command(subcommand)]
        sub: CropSessionSubCmd,
    },
    CropSelection,
    Trim,
    Duplicate {
        #[arg(long)]
        title: Option<String>,
    },
    Rotate90Cw,
    Rotate90Ccw,
    Rotate180,
    FlipH,
    FlipV,
}

#[derive(Subcommand)]
enum LayerSubCmd {
    Add {
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = "paint")]
        kind: String,
        #[arg(long)]
        parent_id: Option<u64>,
    },
    Duplicate {
        id: u64,
    },
    Remove {
        id: u64,
    },
    Select {
        id: u64,
    },
    Rename {
        id: u64,
        name: String,
    },
    Opacity {
        id: u64,
        opacity_pct: u8,
    },
    BlendMode {
        id: u64,
        mode: String,
    },
    ToggleVisibility {
        id: u64,
    },
    ToggleLock {
        id: u64,
    },
    Move {
        #[arg(long)]
        id: Option<u64>,
        #[arg(long)]
        dx: i32,
        #[arg(long)]
        dy: i32,
    },
    MergeDown {
        id: u64,
    },
    MergeVisible,
    Flatten,
    Rasterize {
        #[arg(long)]
        id: Option<u64>,
    },
    Clear {
        #[arg(long)]
        id: Option<u64>,
    },
    Fill {
        #[arg(long)]
        id: Option<u64>,
        #[arg(long)]
        rgba: Option<String>,
        #[arg(long)]
        opacity_pct: Option<u8>,
        #[arg(long)]
        blend_mode: Option<String>,
        #[arg(long)]
        preserve_transparency: bool,
    },
    /// Manage an interactive Layer Style (`fx`) live preview session.
    StylePreview {
        #[command(subcommand)]
        sub: LayerStylePreviewSubCmd,
    },
    /// Transform (or clone) active Paint layer/selection or Vector layer items around their anchor.
    TransformEach {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, default_value_t = 100.0)]
        scale_x: f32,
        #[arg(long, default_value_t = 100.0)]
        scale_y: f32,
        #[arg(long, allow_negative_numbers = true, default_value_t = 0.0)]
        rotate_deg: f32,
        #[arg(long, allow_negative_numbers = true, default_value_t = 0.0)]
        move_x: f32,
        #[arg(long, allow_negative_numbers = true, default_value_t = 0.0)]
        move_y: f32,
        #[arg(long)]
        reflect_h: bool,
        #[arg(long)]
        reflect_v: bool,
        #[arg(long)]
        copy: bool,
    },
    /// Align layers along `left`, `center_h`, `right`, `top`, `center_v`, or `bottom`.
    Align {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long, value_delimiter = ',')]
        layer_ids: Vec<u64>,
        /// One of `left`, `center_h`, `right`, `top`, `center_v`, `bottom`.
        #[arg(long)]
        edge: String,
        #[arg(long)]
        align_to_canvas: bool,
    },
    /// Distribute 3+ layers evenly by `left`, `center_h`, `right`, `top`, `center_v`, `bottom`, `spacing_h`, or `spacing_v`.
    Distribute {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long, value_delimiter = ',')]
        layer_ids: Vec<u64>,
        /// One of `left`, `center_h`, `right`, `top`, `center_v`, `bottom`, `spacing_h`, `spacing_v`.
        #[arg(long)]
        mode: String,
        #[arg(long)]
        align_to_canvas: bool,
    },
    /// Query a layer's miniature RGBA thumbnail (optionally writing decoded PNG to `--out`).
    Thumbnail {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        id: u64,
        #[arg(long, default_value_t = 64)]
        size: u32,
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum CropSessionSubCmd {
    /// Begin an interactive Crop session (defaults to full document bounds).
    Begin {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long, allow_negative_numbers = true)]
        x: Option<i32>,
        #[arg(long, allow_negative_numbers = true)]
        y: Option<i32>,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long, default_value_t = false)]
        delete_cropped_pixels: bool,
    },
    /// Update the active Crop session rectangle, straighten angle, or pixel-deletion flag.
    Update {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long, allow_negative_numbers = true)]
        x: Option<i32>,
        #[arg(long, allow_negative_numbers = true)]
        y: Option<i32>,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long, allow_negative_numbers = true)]
        angle_deg: Option<f32>,
        #[arg(long)]
        delete_cropped_pixels: Option<bool>,
    },
    /// Commit the active Crop session as a single atomic Undo/Redo transaction.
    Commit {
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Cancel the active Crop session without modifying the document or Undo stack.
    Cancel {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(clap::Args)]
struct LayerStyleUpdateArgs {
    /// Optional JSON `LayerStyleConfig` overriding convenience flags.
    #[arg(long)]
    style_json: Option<String>,
    /// Clear all layer effects (`style = None`).
    #[arg(long, default_value_t = false)]
    clear: bool,
    /// Enable Drop Shadow effect.
    #[arg(long, default_value_t = false)]
    drop_shadow: bool,
    /// Drop Shadow RGB hex color (e.g. `#000000`).
    #[arg(long)]
    drop_shadow_color: Option<String>,
    /// Drop Shadow opacity `0..=100`.
    #[arg(long)]
    drop_shadow_opacity: Option<u8>,
    /// Drop Shadow angle in degrees.
    #[arg(long, allow_negative_numbers = true)]
    drop_shadow_angle: Option<i16>,
    /// Drop Shadow distance in pixels.
    #[arg(long)]
    drop_shadow_distance: Option<u16>,
    /// Drop Shadow blur size in pixels.
    #[arg(long)]
    drop_shadow_size: Option<u16>,
    /// Drop Shadow blend mode (`normal`, `multiply`, ...).
    #[arg(long)]
    drop_shadow_blend_mode: Option<String>,
}

#[derive(Subcommand)]
enum LayerStylePreviewSubCmd {
    /// Begin an interactive Layer Style (`fx`) live preview session.
    Begin {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
    },
    /// Update the active Layer Style (`fx`) live preview configuration.
    Update {
        #[arg(long)]
        doc_id: Option<u64>,
        #[command(flatten)]
        args: LayerStyleUpdateArgs,
    },
    /// Commit the active Layer Style (`fx`) live preview session as an Undo/Redo transaction.
    Commit {
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Cancel the active Layer Style (`fx`) live preview session and restore pre-session style.
    Cancel {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum ToolSubCmd {
    Select {
        tool: String,
    },
    Brush {
        #[arg(long)]
        size: Option<u16>,
        #[arg(long)]
        hardness: Option<u8>,
        #[arg(long)]
        opacity: Option<u8>,
        #[arg(long)]
        flow: Option<u8>,
    },
    Fg {
        hex: String,
    },
    Bg {
        hex: String,
    },
    SwapColors,
    ResetColors,
}

#[derive(Subcommand)]
enum PaintSubCmd {
    /// Paint a polyline stroke from `"x1,y1 x2,y2 ..."` coordinate pairs.
    Stroke {
        /// Space-separated `"x,y"` points (e.g. `"10,10 120,80 200,80"`).
        points: String,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        eraser: bool,
    },
    Fill {
        #[arg(long)]
        x: u32,
        #[arg(long)]
        y: u32,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        tolerance: Option<u8>,
        #[arg(long, default_value_t = true)]
        contiguous: bool,
        #[arg(long)]
        grow_px: Option<u8>,
        #[arg(long, default_value_t = false)]
        sample_all_layers: bool,
        #[arg(long, default_value_t = false)]
        use_bg_color: bool,
    },
    Gradient {
        #[arg(long)]
        x0: f32,
        #[arg(long)]
        y0: f32,
        #[arg(long)]
        x1: f32,
        #[arg(long)]
        y1: f32,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, default_value = "linear")]
        kind: String,
        #[arg(long)]
        opacity: Option<u8>,
    },
    /// Interactive live Gradient session (`begin`, `update`, `commit`, `cancel`).
    GradientSession {
        #[command(subcommand)]
        sub: GradientSessionSubCmd,
    },
    /// Retouch & healing brush strokes (`clone`, `heal`, `spot-heal`, `blur`, `dodge`).
    Retouch {
        #[command(subcommand)]
        sub: RetouchSubCmd,
    },
    /// Apply deterministic manual Liquify strokes (`push`, `bloat`, `pucker`, `twirl_cw`, `twirl_ccw`, `smooth`, `reconstruct`, `freeze`, `thaw`).
    Liquify {
        /// Space-separated `"x,y"` or `"x,y@pressure"` points (optional when `--strokes-json` or `reconstruct --reconstruct-pct` is used).
        points: Option<String>,
        /// Liquify tool (`push`, `bloat`, `pucker`, `twirl-cw`, `twirl-ccw`, `smooth`, `reconstruct`, `freeze`, `thaw`).
        #[arg(long, default_value = "push")]
        tool: String,
        #[arg(long, default_value_t = 32.0)]
        radius: f32,
        #[arg(long, default_value_t = 50.0)]
        strength: f32,
        #[arg(long, default_value_t = 50.0)]
        density: f32,
        #[arg(long, default_value_t = 50.0)]
        twirl_rate: f32,
        #[arg(long, default_value_t = 0.0)]
        reconstruct_pct: f32,
        #[arg(long)]
        mesh_density: Option<usize>,
        /// Optional JSON array of `LiquifyStrokeSpec` for multi-stroke batch execution.
        #[arg(long)]
        strokes_json: Option<String>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Edit -> Fill... (`foreground`, `background`, `color`, `pattern`, `clear`).
    EditFill {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        /// One of `foreground`, `background`, `color`, `pattern`, `clear`.
        #[arg(long, default_value = "foreground")]
        kind: String,
        /// Solid RGBA/RGB hex color (used when `--kind color`).
        #[arg(long)]
        color: Option<String>,
        /// Built-in pattern index (used when `--kind pattern`).
        #[arg(long)]
        pattern_index: Option<usize>,
        #[arg(long, default_value_t = 100.0)]
        opacity_pct: f32,
        #[arg(long, default_value = "normal")]
        blend_mode: String,
        #[arg(long)]
        preserve_transparency: bool,
    },
}

#[derive(clap::Args)]
struct GradientSessionArgs {
    #[arg(long, allow_negative_numbers = true)]
    x0: Option<f64>,
    #[arg(long, allow_negative_numbers = true)]
    y0: Option<f64>,
    #[arg(long, allow_negative_numbers = true)]
    x1: Option<f64>,
    #[arg(long, allow_negative_numbers = true)]
    y1: Option<f64>,
    #[arg(long, default_value = "linear")]
    kind: String,
    #[arg(long, default_value = "none")]
    repeat: String,
    #[arg(long, default_value = "normal")]
    blend_mode: String,
    #[arg(long, default_value_t = 100)]
    opacity: u8,
    #[arg(long, default_value_t = false)]
    reverse: bool,
    #[arg(long, default_value_t = false)]
    no_dither: bool,
    /// Optional JSON array of `GradientStop` (defaults to foreground -> background).
    #[arg(long)]
    stops_json: Option<String>,
    /// Optional JSON `GradientParams` overriding individual flags.
    #[arg(long)]
    params_json: Option<String>,
}

#[derive(Subcommand)]
enum GradientSessionSubCmd {
    /// Begin an interactive live Gradient session.
    Begin {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[command(flatten)]
        args: GradientSessionArgs,
    },
    /// Update the active Gradient session parameters and live preview.
    Update {
        #[arg(long)]
        doc_id: Option<u64>,
        #[command(flatten)]
        args: GradientSessionArgs,
    },
    /// Commit the active Gradient session as a single Undo/Redo transaction.
    Commit {
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Cancel the active Gradient session and restore exact pre-session pixels.
    Cancel {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum TransformSubCmd {
    /// Begin an interactive floating Transform session on the active or specified layer.
    Begin {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        /// Transform mode (`free`, `skew`, `distort`, `perspective`, `warp`).
        #[arg(long, default_value = "free")]
        mode: String,
    },
    /// Update the active floating Transform session geometry and live preview.
    Update {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        dx: f32,
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        dy: f32,
        #[arg(long, default_value_t = 1.0, allow_negative_numbers = true)]
        scale_x: f32,
        #[arg(long, default_value_t = 1.0, allow_negative_numbers = true)]
        scale_y: f32,
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        angle_deg: f32,
        /// Four quad corners `"x0,y0 x1,y1 x2,y2 x3,y3"` (`[TL, TR, BR, BL]`) or JSON array.
        #[arg(long)]
        quad: Option<String>,
        /// Optional mode switch (`free`, `skew`, `distort`, `perspective`, `warp`).
        #[arg(long)]
        mode: Option<String>,
    },
    /// Commit the active floating Transform session as a single Undo/Redo transaction.
    Commit {
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Cancel the active floating Transform session and restore exact pre-session pixels.
    Cancel {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum RetouchSubCmd {
    /// Clone Stamp stroke sampling from `(source_x, source_y)`.
    Clone {
        /// Space-separated `"x,y"` or `"x,y@pressure"` points.
        points: String,
        #[arg(long)]
        source_x: Option<f32>,
        #[arg(long)]
        source_y: Option<f32>,
        #[arg(long)]
        aligned: Option<bool>,
        #[arg(long, default_value_t = false)]
        sample_all_layers: bool,
        #[arg(long)]
        radius: Option<f32>,
        #[arg(long)]
        hardness: Option<f32>,
        #[arg(long)]
        opacity: Option<f32>,
        #[arg(long)]
        flow: Option<f32>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Healing Brush stroke transferring source texture onto destination tone.
    Heal {
        /// Space-separated `"x,y"` or `"x,y@pressure"` points.
        points: String,
        #[arg(long)]
        source_x: Option<f32>,
        #[arg(long)]
        source_y: Option<f32>,
        #[arg(long)]
        aligned: Option<bool>,
        #[arg(long, default_value_t = false)]
        sample_all_layers: bool,
        #[arg(long)]
        radius: Option<f32>,
        #[arg(long)]
        hardness: Option<f32>,
        #[arg(long)]
        opacity: Option<f32>,
        #[arg(long)]
        flow: Option<f32>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Spot Healing Brush stroke (automatic harmonic inpaint + texture transfer).
    SpotHeal {
        /// Space-separated `"x,y"` or `"x,y@pressure"` points.
        points: String,
        #[arg(long)]
        radius: Option<f32>,
        #[arg(long)]
        hardness: Option<f32>,
        #[arg(long)]
        opacity: Option<f32>,
        #[arg(long)]
        flow: Option<f32>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Blur / Sharpen / Smudge retouch stroke.
    Blur {
        /// Space-separated `"x,y"` or `"x,y@pressure"` points.
        points: String,
        /// One of `blur`, `sharpen`, `smudge`.
        #[arg(long, default_value = "blur")]
        mode: String,
        #[arg(long)]
        strength: Option<f32>,
        #[arg(long)]
        radius: Option<f32>,
        #[arg(long)]
        hardness: Option<f32>,
        #[arg(long)]
        opacity: Option<f32>,
        #[arg(long)]
        flow: Option<f32>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Dodge / Burn / Sponge tonal retouch stroke.
    Dodge {
        /// Space-separated `"x,y"` or `"x,y@pressure"` points.
        points: String,
        /// One of `dodge`, `burn`, `sponge_saturate`, `sponge_desaturate`.
        #[arg(long, default_value = "dodge")]
        mode: String,
        /// One of `shadows`, `midtones`, `highlights`.
        #[arg(long, default_value = "midtones")]
        range: String,
        #[arg(long)]
        exposure: Option<f32>,
        #[arg(long)]
        radius: Option<f32>,
        #[arg(long)]
        hardness: Option<f32>,
        #[arg(long)]
        opacity: Option<f32>,
        #[arg(long)]
        flow: Option<f32>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum VectorSubCmd {
    Rect {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        width: f32,
        #[arg(long)]
        height: f32,
        #[arg(long)]
        radius: Option<f32>,
        #[arg(long)]
        fill: Option<String>,
        #[arg(long)]
        stroke: Option<String>,
        #[arg(long)]
        stroke_width: Option<f32>,
        #[arg(long)]
        name: Option<String>,
    },
    Ellipse {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        width: f32,
        #[arg(long)]
        height: f32,
        #[arg(long)]
        fill: Option<String>,
        #[arg(long)]
        stroke: Option<String>,
        #[arg(long)]
        stroke_width: Option<f32>,
        #[arg(long)]
        name: Option<String>,
    },
    Line {
        #[arg(long)]
        x0: f32,
        #[arg(long)]
        y0: f32,
        #[arg(long)]
        x1: f32,
        #[arg(long)]
        y1: f32,
        #[arg(long)]
        stroke: Option<String>,
        #[arg(long, default_value_t = 2.0)]
        stroke_width: f32,
        #[arg(long)]
        name: Option<String>,
    },
    Polygon {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        width: f32,
        #[arg(long)]
        height: f32,
        #[arg(long, default_value_t = 5)]
        sides: u8,
        #[arg(long)]
        fill: Option<String>,
    },
    Star {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        width: f32,
        #[arg(long)]
        height: f32,
        #[arg(long, default_value_t = 5)]
        points: u8,
        #[arg(long, default_value_t = 0.45)]
        inner_ratio: f32,
        #[arg(long)]
        fill: Option<String>,
    },
    List {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
    },
    /// Combine two or more closed vector paths via a Boolean set operation (`union`, `subtract`, `intersect`, `exclude`).
    Boolean {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, visible_alias = "item-ids", value_delimiter = ',', num_args = 1.., required = true)]
        items: Vec<u64>,
        #[arg(long)]
        op: String,
    },
    /// Expand (outline) a vector item's stroke into filled closed contour path(s).
    ExpandStroke {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, visible_alias = "item-id")]
        item: u64,
    },
    /// Offset a closed vector path outward (`> 0`) or inward (`< 0`) in pixels.
    OffsetPath {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, visible_alias = "item-id")]
        item: u64,
        #[arg(long, visible_alias = "offset-px", allow_negative_numbers = true)]
        offset: f32,
    },
    /// Join two or more open vector paths by connecting their closest endpoints.
    Join {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, visible_alias = "item-ids", value_delimiter = ',', num_args = 1.., required = true)]
        items: Vec<u64>,
    },
    /// Cut (split) a vector path at anchor index `node_idx`.
    Cut {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, visible_alias = "item-id")]
        item: u64,
        #[arg(long, visible_alias = "node")]
        node_idx: usize,
    },
    /// Append a live editable Text Object onto a Vector layer (auto-creates one if needed).
    AddText {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long)]
        content: String,
        #[arg(long, default_value = "noto_sans")]
        font_key: String,
        #[arg(long, default_value_t = 32.0)]
        font_size: f32,
        #[arg(long, default_value_t = false)]
        bold: bool,
        #[arg(long, default_value_t = false)]
        italic: bool,
        #[arg(long, default_value = "left")]
        align: String,
        #[arg(long)]
        line_height: Option<f32>,
        #[arg(long, allow_negative_numbers = true)]
        x: f32,
        #[arg(long, allow_negative_numbers = true)]
        y: f32,
        #[arg(long, allow_negative_numbers = true)]
        rotation_deg: Option<f32>,
        #[arg(long)]
        fill: Option<String>,
        #[arg(long)]
        stroke: Option<String>,
        #[arg(long)]
        stroke_width: Option<f32>,
    },
    /// Update properties of an existing editable Text Object on a Vector layer.
    UpdateText {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, visible_alias = "item-id")]
        item: u64,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        font_key: Option<String>,
        #[arg(long)]
        font_size: Option<f32>,
        #[arg(long)]
        bold: Option<bool>,
        #[arg(long)]
        italic: Option<bool>,
        #[arg(long)]
        align: Option<String>,
        #[arg(long, allow_negative_numbers = true)]
        x: Option<f32>,
        #[arg(long, allow_negative_numbers = true)]
        y: Option<f32>,
        #[arg(long, allow_negative_numbers = true)]
        rotation_deg: Option<f32>,
        #[arg(long)]
        fill: Option<String>,
        #[arg(long)]
        stroke: Option<String>,
        #[arg(long, default_value_t = false)]
        clear_stroke: bool,
        #[arg(long)]
        stroke_width: Option<f32>,
    },
    /// Rasterize a Vector Text layer cleanly into Paint pixels with atomic Undo/Redo.
    RasterizeText {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum SelectSubCmd {
    All,
    Clear,
    Reselect,
    Invert,
    Rect {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        width: f32,
        #[arg(long)]
        height: f32,
        #[arg(long)]
        feather: Option<f32>,
    },
    Ellipse {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        width: f32,
        #[arg(long)]
        height: f32,
        #[arg(long)]
        feather: Option<f32>,
    },
    Wand {
        #[arg(long)]
        x: u32,
        #[arg(long)]
        y: u32,
        #[arg(long)]
        tolerance: Option<u8>,
        #[arg(long)]
        sample_all_layers: bool,
    },
    Modify {
        /// One of `feather`, `expand`, `contract`, `border`, `smooth`.
        op: String,
        #[arg(long)]
        radius: f32,
    },
    /// Stroke the active selection boundary (`inside`, `center`, `outside`).
    Stroke {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        #[arg(long, default_value_t = 2.0)]
        width: f32,
        #[arg(long, default_value = "#000000ff")]
        color: String,
        /// One of `inside`, `center`, `outside`.
        #[arg(long, default_value = "center")]
        position: String,
        #[arg(long, default_value_t = 100.0)]
        opacity_pct: f32,
        #[arg(long, default_value = "normal")]
        blend_mode: String,
    },
    Info {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum FilterSubCmd {
    Invert,
    Desaturate,
    AutoContrast,
    AutoLevels,
    AutoColor,
    BrightnessContrast {
        #[arg(long, default_value_t = 0.0)]
        brightness: f32,
        #[arg(long, default_value_t = 0.0)]
        contrast: f32,
    },
    Hsl {
        #[arg(long, default_value_t = 0.0)]
        hue: f32,
        #[arg(long, default_value_t = 0.0)]
        saturation: f32,
        #[arg(long, default_value_t = 0.0)]
        lightness: f32,
    },
    GaussianBlur {
        #[arg(long)]
        radius: f32,
    },
    Sharpen {
        #[arg(long, default_value_t = 1.0)]
        amount: f32,
        #[arg(long, default_value_t = 1.5)]
        radius: f32,
    },
    Threshold {
        #[arg(long, default_value_t = 128)]
        level: u8,
    },
    Posterize {
        #[arg(long, default_value_t = 4)]
        levels: u8,
    },
    /// Interactive live Filter Preview session (`begin`, `update`, `commit`, `cancel`).
    Preview {
        #[command(subcommand)]
        sub: FilterPreviewSubCmd,
    },
}

#[derive(Subcommand)]
enum FilterPreviewSubCmd {
    /// Begin an interactive live Filter Preview session.
    Begin {
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long)]
        layer_id: Option<u64>,
        /// Target scope (`active_layer`, `all_layers`, `selection_mask`).
        #[arg(long)]
        apply_target: Option<String>,
    },
    /// Update the active Filter Preview session with a filter specification and live preview.
    Update {
        #[arg(long)]
        doc_id: Option<u64>,
        /// Optional channel target (`rgb`, `red`, `green`, `blue`).
        #[arg(long)]
        channel: Option<String>,
        /// Optional JSON `FilterSpec` (alternative to subcommand).
        #[arg(long)]
        spec_json: Option<String>,
        #[command(subcommand)]
        filter: Option<FilterPreviewSpecSubCmd>,
    },
    /// Commit the active Filter Preview session as a single Undo/Redo transaction.
    Commit {
        #[arg(long)]
        doc_id: Option<u64>,
    },
    /// Cancel the active Filter Preview session and restore exact pre-preview pixels.
    Cancel {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum FilterPreviewSpecSubCmd {
    Invert,
    Desaturate,
    AutoContrast,
    AutoLevels,
    AutoColor,
    BrightnessContrast {
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        brightness: f32,
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        contrast: f32,
    },
    Hsl {
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        hue: f32,
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        saturation: f32,
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        lightness: f32,
    },
    GaussianBlur {
        #[arg(long)]
        radius: f32,
    },
    BoxBlur {
        #[arg(long)]
        radius: u32,
    },
    MotionBlur {
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        angle_deg: f32,
        #[arg(long)]
        distance_px: u32,
    },
    SurfaceBlur {
        #[arg(long)]
        radius: u32,
        #[arg(long)]
        threshold: u8,
    },
    Sharpen {
        #[arg(long, default_value_t = 1.0)]
        amount: f32,
        #[arg(long, default_value_t = 1.5)]
        radius: f32,
    },
    UnsharpMask {
        #[arg(long, default_value_t = 50.0)]
        amount_pct: f32,
        #[arg(long, default_value_t = 1.5)]
        radius_px: f32,
        #[arg(long, default_value_t = 0)]
        threshold: u8,
    },
    HighPass {
        #[arg(long)]
        radius_px: f32,
    },
    AddNoise {
        #[arg(long)]
        amount_pct: f32,
        #[arg(long, default_value_t = false)]
        monochromatic: bool,
        #[arg(long, default_value_t = 1)]
        seed: u64,
    },
    Threshold {
        #[arg(long, default_value_t = 128)]
        level: u8,
    },
    Posterize {
        #[arg(long, default_value_t = 4)]
        levels: u8,
    },
    ColorBalance {
        #[arg(long, default_value = "0,0,0")]
        shadows: String,
        #[arg(long, default_value = "0,0,0")]
        midtones: String,
        #[arg(long, default_value = "0,0,0")]
        highlights: String,
        #[arg(long, default_value_t = true)]
        preserve_luminosity: bool,
    },
}

#[derive(Subcommand)]
enum HistorySubCmd {
    Undo,
    Redo,
    List {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

#[derive(Subcommand)]
enum InputSubCmd {
    Down {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        shift: bool,
        #[arg(long)]
        ctrl: bool,
        #[arg(long)]
        alt: bool,
    },
    Move {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        shift: bool,
        #[arg(long)]
        ctrl: bool,
        #[arg(long)]
        alt: bool,
    },
    Up {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        shift: bool,
        #[arg(long)]
        ctrl: bool,
        #[arg(long)]
        alt: bool,
    },
    /// Atomic `PointerDown` + `PointerUp` at `(x, y)` in document coordinates.
    Click {
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        alt: bool,
    },
    /// Multi-step drag `PointerDown(x0,y0) -> PointerMove(...) -> PointerUp(x1,y1)`.
    Drag {
        #[arg(long)]
        x0: f32,
        #[arg(long)]
        y0: f32,
        #[arg(long)]
        x1: f32,
        #[arg(long)]
        y1: f32,
        #[arg(long, default_value_t = 8)]
        steps: u32,
    },
}

#[derive(Subcommand)]
enum UiSubCmd {
    OpenDialog {
        name: String,
    },
    CloseDialog,
    Zoom {
        zoom_pct: u32,
    },
    Pan {
        #[arg(long)]
        x: i32,
        #[arg(long)]
        y: i32,
    },
    RotateView {
        #[arg(long)]
        deg: f32,
    },
    Mirror {
        enabled: bool,
    },
    CanvasOnly {
        enabled: bool,
    },
}

#[derive(Subcommand)]
enum ProbeSubCmd {
    Pixel {
        #[arg(long)]
        x: u32,
        #[arg(long)]
        y: u32,
        #[arg(long)]
        doc_id: Option<u64>,
        #[arg(long, default_value_t = true)]
        merged: bool,
    },
    Histogram {
        #[arg(long)]
        doc_id: Option<u64>,
    },
}

fn parse_rgb_hex(s: &str) -> Result<[u8; 3], String> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return Err(format!("expected 6-digit hex color `#RRGGBB`, got `{s}`"));
    }
    let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
    let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
    let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
    Ok([r, g, b])
}

fn parse_rgba_hex(s: &str) -> Result<[u8; 4], String> {
    let hex = s.trim().trim_start_matches('#');
    match hex.len() {
        6 => {
            let [r, g, b] = parse_rgb_hex(hex)?;
            Ok([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
            let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
            let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
            let a = u8::from_str_radix(&hex[6..8], 16).map_err(|e| e.to_string())?;
            Ok([r, g, b, a])
        }
        _ => Err(format!(
            "expected `#RRGGBB` or `#RRGGBBAA` color, got `{s}`"
        )),
    }
}

fn parse_points_list(raw: &str) -> Result<Vec<[f32; 2]>, String> {
    let mut out = Vec::new();
    for token in raw.split_whitespace() {
        let (xs, ys) = token
            .split_once(',')
            .ok_or_else(|| format!("invalid point `{token}` (expected `x,y`)"))?;
        let x: f32 = xs.parse().map_err(|_| format!("invalid x `{xs}`"))?;
        let y: f32 = ys.parse().map_err(|_| format!("invalid y `{ys}`"))?;
        out.push([x, y]);
    }
    if out.is_empty() {
        return Err("at least one `x,y` point is required".to_owned());
    }
    Ok(out)
}

fn parse_stroke_points_list(raw: &str) -> Result<Vec<StrokePoint>, String> {
    let mut out = Vec::new();
    for token in raw.split_whitespace() {
        let (xy_part, pressure) = if let Some((xy, p_str)) = token.split_once('@') {
            let p: f32 = p_str
                .parse()
                .map_err(|_| format!("invalid pressure `{p_str}`"))?;
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(format!("pressure `{p}` must be in 0.0..=1.0"));
            }
            (xy, p)
        } else {
            (token, 1.0)
        };
        let (xs, ys) = xy_part
            .split_once(',')
            .ok_or_else(|| format!("invalid point `{token}` (expected `x,y` or `x,y@pressure`)"))?;
        let x: f32 = xs.parse().map_err(|_| format!("invalid x `{xs}`"))?;
        let y: f32 = ys.parse().map_err(|_| format!("invalid y `{ys}`"))?;
        if !x.is_finite() || !y.is_finite() {
            return Err(format!("non-finite coordinate in `{token}`"));
        }
        out.push(StrokePoint { x, y, pressure });
    }
    if out.is_empty() {
        return Err("at least one `x,y` point is required".to_owned());
    }
    Ok(out)
}

fn build_retouch_command(sub: RetouchSubCmd) -> Result<AppCommand, String> {
    match sub {
        RetouchSubCmd::Clone {
            points,
            source_x,
            source_y,
            aligned,
            sample_all_layers,
            radius,
            hardness,
            opacity,
            flow,
            layer_id,
            doc_id,
        } => Ok(AppCommand::RetouchStroke {
            doc_id,
            layer_id,
            op: RetouchOpKind::CloneStamp,
            points: parse_stroke_points_list(&points)?,
            radius,
            hardness,
            opacity,
            flow,
            source_x,
            source_y,
            aligned,
            sample_all_layers: Some(sample_all_layers),
            blur_mode: None,
            strength: None,
            dodge_mode: None,
            tone_range: None,
            exposure: None,
        }),
        RetouchSubCmd::Heal {
            points,
            source_x,
            source_y,
            aligned,
            sample_all_layers,
            radius,
            hardness,
            opacity,
            flow,
            layer_id,
            doc_id,
        } => Ok(AppCommand::RetouchStroke {
            doc_id,
            layer_id,
            op: RetouchOpKind::HealingBrush,
            points: parse_stroke_points_list(&points)?,
            radius,
            hardness,
            opacity,
            flow,
            source_x,
            source_y,
            aligned,
            sample_all_layers: Some(sample_all_layers),
            blur_mode: None,
            strength: None,
            dodge_mode: None,
            tone_range: None,
            exposure: None,
        }),
        RetouchSubCmd::SpotHeal {
            points,
            radius,
            hardness,
            opacity,
            flow,
            layer_id,
            doc_id,
        } => Ok(AppCommand::RetouchStroke {
            doc_id,
            layer_id,
            op: RetouchOpKind::SpotHeal,
            points: parse_stroke_points_list(&points)?,
            radius,
            hardness,
            opacity,
            flow,
            source_x: None,
            source_y: None,
            aligned: None,
            sample_all_layers: None,
            blur_mode: None,
            strength: None,
            dodge_mode: None,
            tone_range: None,
            exposure: None,
        }),
        RetouchSubCmd::Blur {
            points,
            mode,
            strength,
            radius,
            hardness,
            opacity,
            flow,
            layer_id,
            doc_id,
        } => {
            let b_mode: RetouchBlurMode = parse_enum_snake(&mode, "retouch blur mode")?;
            let op = match b_mode {
                RetouchBlurMode::Blur => RetouchOpKind::Blur,
                RetouchBlurMode::Sharpen => RetouchOpKind::Sharpen,
                RetouchBlurMode::Smudge => RetouchOpKind::Smudge,
            };
            Ok(AppCommand::RetouchStroke {
                doc_id,
                layer_id,
                op,
                points: parse_stroke_points_list(&points)?,
                radius,
                hardness,
                opacity,
                flow,
                source_x: None,
                source_y: None,
                aligned: None,
                sample_all_layers: None,
                blur_mode: Some(b_mode),
                strength,
                dodge_mode: None,
                tone_range: None,
                exposure: None,
            })
        }
        RetouchSubCmd::Dodge {
            points,
            mode,
            range,
            exposure,
            radius,
            hardness,
            opacity,
            flow,
            layer_id,
            doc_id,
        } => {
            let d_mode: RetouchDodgeMode = parse_enum_snake(&mode, "retouch dodge mode")?;
            let t_range: RetouchToneRange = parse_enum_snake(&range, "retouch tone range")?;
            let op = match d_mode {
                RetouchDodgeMode::Dodge => RetouchOpKind::Dodge,
                RetouchDodgeMode::Burn => RetouchOpKind::Burn,
                RetouchDodgeMode::SpongeSaturate => RetouchOpKind::SpongeSaturate,
                RetouchDodgeMode::SpongeDesaturate => RetouchOpKind::SpongeDesaturate,
            };
            Ok(AppCommand::RetouchStroke {
                doc_id,
                layer_id,
                op,
                points: parse_stroke_points_list(&points)?,
                radius,
                hardness,
                opacity,
                flow,
                source_x: None,
                source_y: None,
                aligned: None,
                sample_all_layers: None,
                blur_mode: None,
                strength: None,
                dodge_mode: Some(d_mode),
                tone_range: Some(t_range),
                exposure,
            })
        }
    }
}

fn build_vector_path_op_command(sub: VectorSubCmd) -> Result<AppCommand, String> {
    match sub {
        VectorSubCmd::Boolean {
            doc_id,
            layer_id,
            items,
            op,
        } => {
            let op: CoreBooleanPathOp = parse_enum_snake(&op, "boolean op")?;
            Ok(AppCommand::BooleanVectorPaths {
                doc_id,
                layer_id,
                item_ids: items,
                op,
            })
        }
        VectorSubCmd::ExpandStroke {
            doc_id,
            layer_id,
            item,
        } => Ok(AppCommand::ExpandVectorStroke {
            doc_id,
            layer_id,
            item_id: item,
        }),
        VectorSubCmd::OffsetPath {
            doc_id,
            layer_id,
            item,
            offset,
        } => Ok(AppCommand::OffsetVectorPath {
            doc_id,
            layer_id,
            item_id: item,
            offset_px: offset,
        }),
        VectorSubCmd::Join {
            doc_id,
            layer_id,
            items,
        } => Ok(AppCommand::JoinVectorPaths {
            doc_id,
            layer_id,
            item_ids: items,
        }),
        VectorSubCmd::Cut {
            doc_id,
            layer_id,
            item,
            node_idx,
        } => Ok(AppCommand::CutVectorPath {
            doc_id,
            layer_id,
            item_id: item,
            node_idx,
        }),
        _ => Err("not a vector path op subcommand".to_owned()),
    }
}

fn build_vector_text_command(sub: VectorSubCmd) -> Result<AppCommand, String> {
    match sub {
        VectorSubCmd::AddText {
            doc_id,
            layer_id,
            content,
            font_key,
            font_size,
            bold,
            italic,
            align,
            line_height,
            x,
            y,
            rotation_deg,
            fill,
            stroke,
            stroke_width,
        } => {
            let align: CoreTextAlign = parse_enum_snake(&align, "text align")?;
            let fill = fill.as_deref().map(parse_rgba_hex).transpose()?;
            let stroke = stroke.as_deref().map(parse_rgba_hex).transpose()?;
            Ok(AppCommand::AddVectorText {
                doc_id,
                layer_id,
                content,
                font_key,
                font_size,
                bold,
                italic,
                align,
                line_height,
                x,
                y,
                rotation_deg,
                fill,
                stroke,
                stroke_width,
            })
        }
        VectorSubCmd::UpdateText {
            doc_id,
            layer_id,
            item,
            content,
            font_key,
            font_size,
            bold,
            italic,
            align,
            x,
            y,
            rotation_deg,
            fill,
            stroke,
            clear_stroke,
            stroke_width,
        } => {
            if clear_stroke && stroke.is_some() {
                return Err("cannot specify both --stroke and --clear-stroke".to_owned());
            }
            let align = align
                .as_deref()
                .map(|s| parse_enum_snake::<CoreTextAlign>(s, "text align"))
                .transpose()?;
            let fill = fill.as_deref().map(parse_rgba_hex).transpose()?;
            let stroke = if clear_stroke {
                Some(None)
            } else {
                stroke.as_deref().map(parse_rgba_hex).transpose()?.map(Some)
            };
            Ok(AppCommand::UpdateVectorText {
                doc_id,
                layer_id,
                item_id: item,
                content,
                font_key,
                font_size,
                bold,
                italic,
                align,
                x,
                y,
                rotation_deg,
                fill,
                stroke,
                stroke_width,
            })
        }
        VectorSubCmd::RasterizeText { doc_id, layer_id } => {
            Ok(AppCommand::RasterizeTextLayer { doc_id, layer_id })
        }
        _ => Err("not a vector text subcommand".to_owned()),
    }
}

fn parse_enum_snake<T: serde::de::DeserializeOwned>(s: &str, label: &str) -> Result<T, String> {
    let norm = s.trim().to_ascii_lowercase().replace('-', "_");
    serde_json::from_value(serde_json::Value::String(norm))
        .map_err(|e| format!("invalid {label} `{s}`: {e}"))
}

#[allow(clippy::too_many_arguments)]
fn build_edit_fill_command(
    doc_id: Option<u64>,
    layer_id: Option<u64>,
    kind: &str,
    color: Option<String>,
    pattern_index: Option<usize>,
    opacity_pct: f32,
    blend_mode: &str,
    preserve_transparency: bool,
) -> Result<AppCommand, String> {
    let parsed_kind: CoreEditFillKind = parse_enum_snake(kind, "edit fill kind")?;
    let parsed_color = color.as_deref().map(parse_rgba_hex).transpose()?;
    let parsed_bm: BlendMode = parse_enum_snake(blend_mode, "blend mode")?;
    Ok(AppCommand::EditFill {
        doc_id,
        layer_id,
        kind: parsed_kind,
        color: parsed_color,
        pattern_index,
        opacity_pct,
        blend_mode: parsed_bm,
        preserve_transparency,
    })
}

fn build_stroke_selection_command(
    doc_id: Option<u64>,
    layer_id: Option<u64>,
    width_px: f32,
    color: &str,
    position: &str,
    opacity_pct: f32,
    blend_mode: &str,
) -> Result<AppCommand, String> {
    let parsed_color = parse_rgba_hex(color)?;
    let parsed_pos: CoreStrokePosition = parse_enum_snake(position, "stroke position")?;
    let parsed_bm: BlendMode = parse_enum_snake(blend_mode, "blend mode")?;
    Ok(AppCommand::StrokeSelection {
        doc_id,
        layer_id,
        width_px,
        color: parsed_color,
        position: parsed_pos,
        opacity_pct,
        blend_mode: parsed_bm,
    })
}

fn build_align_layers_command(
    doc_id: Option<u64>,
    layer_ids: Vec<u64>,
    edge: &str,
    align_to_canvas: bool,
) -> Result<AppCommand, String> {
    let parsed_edge: CoreAlignEdge = parse_enum_snake(edge, "align edge")?;
    Ok(AppCommand::AlignLayers {
        doc_id,
        layer_ids,
        edge: parsed_edge,
        align_to_canvas,
    })
}

fn build_distribute_layers_command(
    doc_id: Option<u64>,
    layer_ids: Vec<u64>,
    mode: &str,
    align_to_canvas: bool,
) -> Result<AppCommand, String> {
    let parsed_mode: CoreDistributeMode = parse_enum_snake(mode, "distribute mode")?;
    Ok(AppCommand::DistributeLayers {
        doc_id,
        layer_ids,
        mode: parsed_mode,
        align_to_canvas,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_liquify_command(
    points: Option<String>,
    tool: String,
    radius: f32,
    strength: f32,
    density: f32,
    twirl_rate: f32,
    reconstruct_pct: f32,
    mesh_density: Option<usize>,
    strokes_json: Option<String>,
    layer_id: Option<u64>,
    doc_id: Option<u64>,
) -> Result<AppCommand, String> {
    let strokes = if let Some(json_str) = strokes_json {
        serde_json::from_str::<Vec<LiquifyStrokeSpec>>(&json_str)
            .map_err(|e| format!("invalid --strokes-json: {e}"))?
    } else {
        let op: LiquifyOpKind = parse_enum_snake(&tool, "liquify tool")?;
        let pts = match points.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => parse_stroke_points_list(raw)?,
            None => Vec::new(),
        };
        if pts.is_empty() && !(op == LiquifyOpKind::Reconstruct && reconstruct_pct > 0.0) {
            return Err(
                "liquify requires points (e.g. \"20,20 40,20\") or --reconstruct-pct > 0 for reconstruct"
                    .to_owned(),
            );
        }
        vec![LiquifyStrokeSpec {
            tool: op,
            points: pts,
            radius,
            strength,
            density,
            twirl_rate,
            reconstruct_pct,
        }]
    };
    Ok(AppCommand::ApplyLiquify {
        doc_id,
        layer_id,
        strokes,
        mesh_density,
    })
}

fn parse_quad_corners(raw: &str) -> Result<[[f32; 2]; 4], String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') {
        return serde_json::from_str::<[[f32; 2]; 4]>(trimmed)
            .map_err(|e| format!("invalid --quad JSON: {e}"));
    }
    let pts = parse_points_list(trimmed)?;
    if pts.len() != 4 {
        return Err(format!(
            "--quad requires exactly 4 points [TL TR BR BL], got {}",
            pts.len()
        ));
    }
    Ok([pts[0], pts[1], pts[2], pts[3]])
}

fn build_transform_command(sub: TransformSubCmd) -> Result<AppCommand, String> {
    match sub {
        TransformSubCmd::Begin {
            doc_id,
            layer_id,
            mode,
        } => {
            let parsed_mode: CoreTransformMode = parse_enum_snake(&mode, "transform mode")?;
            Ok(AppCommand::BeginTransform {
                doc_id,
                layer_id,
                mode: parsed_mode,
            })
        }
        TransformSubCmd::Update {
            doc_id,
            dx,
            dy,
            scale_x,
            scale_y,
            angle_deg,
            quad,
            mode,
        } => {
            let quad_corners = quad.as_deref().map(parse_quad_corners).transpose()?;
            let parsed_mode = mode
                .as_deref()
                .map(|m| parse_enum_snake::<CoreTransformMode>(m, "transform mode"))
                .transpose()?;
            Ok(AppCommand::UpdateTransform {
                doc_id,
                dx,
                dy,
                scale_x,
                scale_y,
                angle_deg,
                quad_corners,
                mode: parsed_mode,
            })
        }
        TransformSubCmd::Commit { doc_id } => Ok(AppCommand::CommitTransform { doc_id }),
        TransformSubCmd::Cancel { doc_id } => Ok(AppCommand::CancelTransform { doc_id }),
    }
}

fn parse_triplet_f32(s: &str, label: &str) -> Result<[f32; 3], String> {
    let parts: Vec<&str> = s.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(format!("{label} must have 3 comma-separated floats: '{s}'"));
    }
    let a = parts[0]
        .parse::<f32>()
        .map_err(|_| format!("invalid float in {label}: '{}'", parts[0]))?;
    let b = parts[1]
        .parse::<f32>()
        .map_err(|_| format!("invalid float in {label}: '{}'", parts[1]))?;
    let c = parts[2]
        .parse::<f32>()
        .map_err(|_| format!("invalid float in {label}: '{}'", parts[2]))?;
    Ok([a, b, c])
}

fn build_filter_preview_spec(sub: FilterPreviewSpecSubCmd) -> Result<FilterSpec, String> {
    Ok(match sub {
        FilterPreviewSpecSubCmd::Invert => FilterSpec::Invert,
        FilterPreviewSpecSubCmd::Desaturate => FilterSpec::Desaturate,
        FilterPreviewSpecSubCmd::AutoContrast => FilterSpec::AutoContrast,
        FilterPreviewSpecSubCmd::AutoLevels => FilterSpec::AutoLevels,
        FilterPreviewSpecSubCmd::AutoColor => FilterSpec::AutoColor,
        FilterPreviewSpecSubCmd::BrightnessContrast {
            brightness,
            contrast,
        } => FilterSpec::BrightnessContrast {
            brightness,
            contrast,
        },
        FilterPreviewSpecSubCmd::Hsl {
            hue,
            saturation,
            lightness,
        } => FilterSpec::Hsl {
            hue_deg: hue,
            saturation,
            lightness,
        },
        FilterPreviewSpecSubCmd::GaussianBlur { radius } => FilterSpec::GaussianBlur { radius },
        FilterPreviewSpecSubCmd::BoxBlur { radius } => FilterSpec::BoxBlur { radius },
        FilterPreviewSpecSubCmd::MotionBlur {
            angle_deg,
            distance_px,
        } => FilterSpec::MotionBlur {
            angle_deg,
            distance_px,
        },
        FilterPreviewSpecSubCmd::SurfaceBlur { radius, threshold } => {
            FilterSpec::SurfaceBlur { radius, threshold }
        }
        FilterPreviewSpecSubCmd::Sharpen { amount, radius } => {
            FilterSpec::Sharpen { amount, radius }
        }
        FilterPreviewSpecSubCmd::UnsharpMask {
            amount_pct,
            radius_px,
            threshold,
        } => FilterSpec::UnsharpMask {
            amount_pct,
            radius_px,
            threshold,
        },
        FilterPreviewSpecSubCmd::HighPass { radius_px } => FilterSpec::HighPass { radius_px },
        FilterPreviewSpecSubCmd::AddNoise {
            amount_pct,
            monochromatic,
            seed,
        } => FilterSpec::AddNoise {
            amount_pct,
            monochromatic,
            seed,
        },
        FilterPreviewSpecSubCmd::Threshold { level } => FilterSpec::Threshold { level },
        FilterPreviewSpecSubCmd::Posterize { levels } => FilterSpec::Posterize { levels },
        FilterPreviewSpecSubCmd::ColorBalance {
            shadows,
            midtones,
            highlights,
            preserve_luminosity,
        } => FilterSpec::ColorBalance {
            shadows: parse_triplet_f32(&shadows, "shadows")?,
            midtones: parse_triplet_f32(&midtones, "midtones")?,
            highlights: parse_triplet_f32(&highlights, "highlights")?,
            preserve_luminosity,
        },
    })
}

fn build_filter_preview_command(sub: FilterPreviewSubCmd) -> Result<AppCommand, String> {
    match sub {
        FilterPreviewSubCmd::Begin {
            doc_id,
            layer_id,
            apply_target,
        } => {
            let parsed_target = apply_target
                .as_deref()
                .map(|t| parse_enum_snake::<CoreFilterTarget>(t, "apply target"))
                .transpose()?;
            Ok(AppCommand::BeginFilterPreview {
                doc_id,
                layer_id,
                apply_target: parsed_target,
            })
        }
        FilterPreviewSubCmd::Update {
            doc_id,
            channel,
            spec_json,
            filter,
        } => {
            let parsed_channel = channel
                .as_deref()
                .map(|c| parse_enum_snake::<CoreChannelTarget>(c, "channel target"))
                .transpose()?;
            let spec = if let Some(raw) = spec_json {
                serde_json::from_str::<FilterSpec>(&raw)
                    .map_err(|e| format!("invalid --spec-json: {e}"))?
            } else if let Some(f) = filter {
                build_filter_preview_spec(f)?
            } else {
                return Err("Specify a filter subcommand or --spec-json".to_owned());
            };
            Ok(AppCommand::UpdateFilterPreview {
                doc_id,
                spec,
                channel: parsed_channel,
            })
        }
        FilterPreviewSubCmd::Commit { doc_id } => Ok(AppCommand::CommitFilterPreview { doc_id }),
        FilterPreviewSubCmd::Cancel { doc_id } => Ok(AppCommand::CancelFilterPreview { doc_id }),
    }
}

fn build_gradient_params(args: GradientSessionArgs) -> Result<GradientParams, String> {
    if let Some(raw) = args.params_json {
        return serde_json::from_str::<GradientParams>(&raw)
            .map_err(|e| format!("invalid --params-json: {e}"));
    }
    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (args.x0, args.y0, args.x1, args.y1) else {
        return Err("Specify --x0, --y0, --x1, --y1 or --params-json".to_owned());
    };
    let kind: GradientKind = parse_enum_snake(&args.kind, "gradient kind")?;
    let repeat: GradientRepeat = parse_enum_snake(&args.repeat, "gradient repeat")?;
    let blend_mode: BlendMode = parse_enum_snake(&args.blend_mode, "blend mode")?;
    let stops = match args.stops_json {
        Some(raw) => serde_json::from_str::<Vec<GradientStop>>(&raw)
            .map_err(|e| format!("invalid --stops-json: {e}"))?,
        None => Vec::new(),
    };
    Ok(GradientParams {
        start: [x0, y0],
        end: [x1, y1],
        stops,
        kind,
        repeat,
        blend_mode,
        opacity: f32::from(args.opacity.min(100)) / 100.0,
        reverse: args.reverse,
        dither: !args.no_dither,
    })
}

fn build_crop_session_command(sub: CropSessionSubCmd) -> AppCommand {
    match sub {
        CropSessionSubCmd::Begin {
            doc_id,
            x,
            y,
            width,
            height,
            delete_cropped_pixels,
        } => AppCommand::BeginCrop {
            doc_id,
            x,
            y,
            width,
            height,
            delete_cropped_pixels,
        },
        CropSessionSubCmd::Update {
            doc_id,
            x,
            y,
            width,
            height,
            angle_deg,
            delete_cropped_pixels,
        } => AppCommand::UpdateCrop {
            doc_id,
            x,
            y,
            width,
            height,
            angle_deg,
            delete_cropped_pixels,
        },
        CropSessionSubCmd::Commit { doc_id } => AppCommand::CommitCrop { doc_id },
        CropSessionSubCmd::Cancel { doc_id } => AppCommand::CancelCrop { doc_id },
    }
}

fn build_layer_style_preview_command(sub: LayerStylePreviewSubCmd) -> Result<AppCommand, String> {
    match sub {
        LayerStylePreviewSubCmd::Begin { doc_id, layer_id } => {
            Ok(AppCommand::BeginLayerStylePreview { doc_id, layer_id })
        }
        LayerStylePreviewSubCmd::Update { doc_id, args } => {
            let style = if args.clear {
                None
            } else if let Some(raw) = args.style_json {
                Some(
                    serde_json::from_str::<LayerStyleConfig>(&raw)
                        .map_err(|e| format!("invalid --style-json: {e}"))?,
                )
            } else if args.drop_shadow
                || args.drop_shadow_color.is_some()
                || args.drop_shadow_opacity.is_some()
                || args.drop_shadow_angle.is_some()
                || args.drop_shadow_distance.is_some()
                || args.drop_shadow_size.is_some()
                || args.drop_shadow_blend_mode.is_some()
            {
                let mut cfg = LayerStyleConfig::default();
                cfg.drop_shadow.enabled = true;
                if let Some(hex) = args.drop_shadow_color.as_deref() {
                    cfg.drop_shadow.color = parse_rgb_hex(hex)?;
                }
                if let Some(op) = args.drop_shadow_opacity {
                    cfg.drop_shadow.opacity_pct = op.min(100);
                }
                if let Some(ang) = args.drop_shadow_angle {
                    cfg.drop_shadow.angle_deg = ang;
                }
                if let Some(dist) = args.drop_shadow_distance {
                    cfg.drop_shadow.distance_px = dist;
                }
                if let Some(sz) = args.drop_shadow_size {
                    cfg.drop_shadow.size_px = sz;
                }
                if let Some(bm) = args.drop_shadow_blend_mode.as_deref() {
                    cfg.drop_shadow.blend_mode = parse_enum_snake::<BlendMode>(bm, "blend mode")?;
                }
                Some(cfg)
            } else {
                return Err("Specify --clear, --style-json, or --drop-shadow* flags".to_owned());
            };
            Ok(AppCommand::UpdateLayerStylePreview { doc_id, style })
        }
        LayerStylePreviewSubCmd::Commit { doc_id } => {
            Ok(AppCommand::CommitLayerStylePreview { doc_id })
        }
        LayerStylePreviewSubCmd::Cancel { doc_id } => {
            Ok(AppCommand::CancelLayerStylePreview { doc_id })
        }
    }
}

fn build_gradient_session_command(sub: GradientSessionSubCmd) -> Result<AppCommand, String> {
    match sub {
        GradientSessionSubCmd::Begin {
            doc_id,
            layer_id,
            args,
        } => Ok(AppCommand::BeginGradient {
            doc_id,
            layer_id,
            params: build_gradient_params(args)?,
        }),
        GradientSessionSubCmd::Update { doc_id, args } => Ok(AppCommand::UpdateGradient {
            doc_id,
            params: build_gradient_params(args)?,
        }),
        GradientSessionSubCmd::Commit { doc_id } => Ok(AppCommand::CommitGradient { doc_id }),
        GradientSessionSubCmd::Cancel { doc_id } => Ok(AppCommand::CancelGradient { doc_id }),
    }
}

fn send_cmd_seq(
    rt: &tokio::runtime::Runtime,
    socket_path: &Path,
    cmds: Vec<AppCommand>,
    pretty: bool,
) -> ExitCode {
    let mut results = Vec::with_capacity(cmds.len());
    for cmd in cmds {
        let req = IpcRequest::<AppCommand, AppQuery>::Dispatch {
            envelope: Envelope::new(next_req_id("cli"), ClientKind::Cli, cmd),
        };
        match rt.block_on(send_once::<AppCommand, AppQuery, AppEvent>(
            socket_path,
            &req,
        )) {
            Ok(resp) => {
                let failed = matches!(&resp, IpcResponse::Command { response } if !response.ok);
                if results.is_empty() && failed {
                    let _ = print_ipc_response(&resp, pretty);
                    return ExitCode::FAILURE;
                }
                results.push(resp);
                if failed {
                    print_json(
                        &serde_json::json!({ "ok": false, "results": results }),
                        pretty,
                    );
                    return ExitCode::FAILURE;
                }
            }
            Err(err) => {
                print_json(&serde_json::json!({ "ok": false, "error": err }), pretty);
                return ExitCode::FAILURE;
            }
        }
    }
    if results.len() == 1 {
        let _ = print_ipc_response(&results[0], pretty);
    } else {
        print_json(
            &serde_json::json!({ "ok": true, "count": results.len(), "results": results }),
            pretty,
        );
    }
    ExitCode::SUCCESS
}

fn fail_json(msg: impl Into<String>, pretty: bool) -> ExitCode {
    print_json(
        &serde_json::json!({ "ok": false, "error": msg.into() }),
        pretty,
    );
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let branding = AppBranding::simple(APP_SLUG, APP_ID_BASE, APP_DISPLAY_NAME, APP_ENV_PREFIX);
    let prof = Profile::resolve(
        cli.profile.as_deref(),
        cli.sandbox_dir,
        &branding.env_prefix,
    )
    .expect("profile");
    let id = AppIdentity::new(
        branding,
        prof,
        cli.instance.as_deref(),
        env!("CARGO_PKG_VERSION"),
        1,
    )
    .expect("identity");
    let paths = AppPaths::for_identity(&id);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio");

    let dispatch_one = |cmd: AppCommand| -> IpcRequest<AppCommand, AppQuery> {
        IpcRequest::Dispatch {
            envelope: Envelope::new(next_req_id("cli"), ClientKind::Cli, cmd),
        }
    };

    let mut out_png_path: Option<PathBuf> = None;
    let req: IpcRequest<AppCommand, AppQuery> = match cli.cmd {
        SubCmd::Logs { last, request_id } => {
            match read_log_entries(&paths.log_dir, APP_SLUG, Some(last), request_id.as_deref()) {
                Ok(entries) => {
                    print_json(
                        &serde_json::json!({
                            "ok": true,
                            "log_dir": paths.log_dir,
                            "count": entries.len(),
                            "entries": entries,
                        }),
                        cli.pretty,
                    );
                    return ExitCode::SUCCESS;
                }
                Err(err) => return fail_json(err.to_string(), cli.pretty),
            }
        }
        SubCmd::Journal { limit } => {
            let jpath = paths.journal_file();
            match Journal::read_records::<AppCommand>(&jpath, Some(limit)) {
                Ok(records) => {
                    print_json(
                        &serde_json::json!({
                            "ok": true,
                            "journal_path": jpath,
                            "count": records.len(),
                            "records": records,
                        }),
                        cli.pretty,
                    );
                    return ExitCode::SUCCESS;
                }
                Err(err) => return fail_json(err.to_string(), cli.pretty),
            }
        }
        SubCmd::Batch { file } => {
            let reader: Box<dyn BufRead> = if file == "-" {
                Box::new(BufReader::new(std::io::stdin()))
            } else {
                match std::fs::File::open(&file) {
                    Ok(f) => Box::new(BufReader::new(f)),
                    Err(e) => return fail_json(e.to_string(), cli.pretty),
                }
            };
            let mut cmds = Vec::new();
            for (idx, line) in reader.lines().enumerate() {
                let line = match line {
                    Ok(l) => l,
                    Err(e) => return fail_json(e.to_string(), cli.pretty),
                };
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                match serde_json::from_str::<AppCommand>(trimmed) {
                    Ok(cmd) => cmds.push(cmd),
                    Err(e) => return fail_json(format!("line {}: {e}", idx + 1), cli.pretty),
                }
            }
            return send_cmd_seq(&rt, &paths.socket_path, cmds, cli.pretty);
        }
        SubCmd::Doc(sub) => match sub {
            DocSubCmd::New {
                title,
                width,
                height,
                dpi,
                bg_hex,
            } => {
                let bg = match bg_hex.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::NewDocument {
                    title,
                    width: Some(width),
                    height: Some(height),
                    dpi: Some(dpi),
                    unit: None,
                    color_model: None,
                    bit_depth: None,
                    color_profile: None,
                    background_mode: None,
                    background_rgba: bg,
                    add_empty_layer: Some(true),
                })
            }
            DocSubCmd::Open { path } => dispatch_one(AppCommand::OpenFile { path }),
            DocSubCmd::Save { id, path } => dispatch_one(AppCommand::SaveDocument { id, path }),
            DocSubCmd::Export { path } => dispatch_one(AppCommand::ExportImage { path }),
            DocSubCmd::Close { id } => dispatch_one(AppCommand::CloseDocument { id }),
            DocSubCmd::Select { id } => dispatch_one(AppCommand::SelectDocument { id }),
            DocSubCmd::ResizeImage {
                width,
                height,
                filter,
            } => {
                let f: ResampleFilter = match parse_enum_snake(&filter, "resample filter") {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::ResizeImage {
                    width,
                    height,
                    filter: f,
                })
            }
            DocSubCmd::ResizeCanvas {
                width,
                height,
                anchor_x,
                anchor_y,
            } => dispatch_one(AppCommand::ResizeCanvas {
                width,
                height,
                anchor: [anchor_x.min(2), anchor_y.min(2)],
                background_rgba: None,
            }),
            DocSubCmd::Crop {
                x,
                y,
                width,
                height,
            } => dispatch_one(AppCommand::CropDocument {
                x,
                y,
                width,
                height,
                delete_pixels: false,
            }),
            DocSubCmd::CropSession { sub } => dispatch_one(build_crop_session_command(sub)),
            DocSubCmd::CropSelection => dispatch_one(AppCommand::CropToSelection),
            DocSubCmd::Trim => dispatch_one(AppCommand::TrimTransparent),
            DocSubCmd::Duplicate { title } => {
                dispatch_one(AppCommand::DuplicateActiveDocument { title })
            }
            DocSubCmd::Rotate90Cw => dispatch_one(AppCommand::TransformDocument {
                op: DocumentTransformOp::Rotate90Cw,
            }),
            DocSubCmd::Rotate90Ccw => dispatch_one(AppCommand::TransformDocument {
                op: DocumentTransformOp::Rotate90Ccw,
            }),
            DocSubCmd::Rotate180 => dispatch_one(AppCommand::TransformDocument {
                op: DocumentTransformOp::Rotate180,
            }),
            DocSubCmd::FlipH => dispatch_one(AppCommand::TransformDocument {
                op: DocumentTransformOp::FlipHorizontal,
            }),
            DocSubCmd::FlipV => dispatch_one(AppCommand::TransformDocument {
                op: DocumentTransformOp::FlipVertical,
            }),
        },
        SubCmd::Layer(sub) => match sub {
            LayerSubCmd::Add {
                name,
                kind,
                parent_id,
            } => {
                let k: LayerNodeKind = match parse_enum_snake(&kind, "layer kind") {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::AddLayerOfKind {
                    kind: k,
                    name,
                    parent_id,
                })
            }
            LayerSubCmd::Duplicate { id } => dispatch_one(AppCommand::DuplicateLayer { id }),
            LayerSubCmd::Remove { id } => dispatch_one(AppCommand::RemoveLayer { id }),
            LayerSubCmd::Select { id } => dispatch_one(AppCommand::SelectLayer { id }),
            LayerSubCmd::Rename { id, name } => dispatch_one(AppCommand::RenameLayer { id, name }),
            LayerSubCmd::Opacity { id, opacity_pct } => {
                dispatch_one(AppCommand::SetLayerOpacity { id, opacity_pct })
            }
            LayerSubCmd::BlendMode { id, mode } => {
                let bm: BlendMode = match parse_enum_snake(&mode, "blend mode") {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::SetLayerBlendMode { id, blend_mode: bm })
            }
            LayerSubCmd::ToggleVisibility { id } => {
                dispatch_one(AppCommand::ToggleLayerVisibility { id })
            }
            LayerSubCmd::ToggleLock { id } => dispatch_one(AppCommand::ToggleLayerLock { id }),
            LayerSubCmd::Move { id, dx, dy } => {
                dispatch_one(AppCommand::TranslateLayer { id, dx, dy })
            }
            LayerSubCmd::MergeDown { id } => dispatch_one(AppCommand::MergeLayerDown { id }),
            LayerSubCmd::MergeVisible => dispatch_one(AppCommand::MergeVisibleLayers),
            LayerSubCmd::Flatten => dispatch_one(AppCommand::FlattenImage),
            LayerSubCmd::Rasterize { id } => dispatch_one(AppCommand::RasterizeLayer { id }),
            LayerSubCmd::Clear { id } => {
                dispatch_one(AppCommand::ClearActiveLayer { layer_id: id })
            }
            LayerSubCmd::Fill {
                id,
                rgba,
                opacity_pct,
                blend_mode,
                preserve_transparency,
            } => {
                let parsed_rgba = match rgba.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                let parsed_bm = match blend_mode
                    .as_deref()
                    .map(|m| parse_enum_snake::<BlendMode>(m, "blend mode"))
                    .transpose()
                {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::FillLayerWithColor {
                    layer_id: id,
                    rgba: parsed_rgba,
                    opacity_pct,
                    blend_mode: parsed_bm,
                    preserve_transparency,
                })
            }
            LayerSubCmd::StylePreview { sub } => match build_layer_style_preview_command(sub) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            LayerSubCmd::TransformEach {
                doc_id,
                layer_id,
                scale_x,
                scale_y,
                rotate_deg,
                move_x,
                move_y,
                reflect_h,
                reflect_v,
                copy,
            } => dispatch_one(AppCommand::TransformEach {
                doc_id,
                layer_id,
                scale_x_pct: scale_x,
                scale_y_pct: scale_y,
                rotate_deg,
                move_x,
                move_y,
                reflect_h,
                reflect_v,
                copy,
            }),
            LayerSubCmd::Align {
                doc_id,
                layer_ids,
                edge,
                align_to_canvas,
            } => match build_align_layers_command(doc_id, layer_ids, &edge, align_to_canvas) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            LayerSubCmd::Distribute {
                doc_id,
                layer_ids,
                mode,
                align_to_canvas,
            } => match build_distribute_layers_command(doc_id, layer_ids, &mode, align_to_canvas) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            LayerSubCmd::Thumbnail {
                doc_id,
                id,
                size,
                out,
            } => {
                out_png_path = out;
                IpcRequest::Query {
                    query: AppQuery::LayerThumbnail {
                        doc_id,
                        layer_id: id,
                        size,
                    },
                }
            }
        },
        SubCmd::Tool(sub) => match sub {
            ToolSubCmd::Select { tool } => {
                let t: ToolId = match parse_enum_snake(&tool, "tool") {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::SelectTool { tool: t })
            }
            ToolSubCmd::Brush {
                size,
                hardness,
                opacity,
                flow,
            } => dispatch_one(AppCommand::SetBrushOptions {
                size,
                hardness,
                opacity,
                flow,
            }),
            ToolSubCmd::Fg { hex } => match parse_rgb_hex(&hex) {
                Ok(rgb) => dispatch_one(AppCommand::SetForegroundColor { rgb }),
                Err(e) => return fail_json(e, cli.pretty),
            },
            ToolSubCmd::Bg { hex } => match parse_rgb_hex(&hex) {
                Ok(rgb) => dispatch_one(AppCommand::SetBackgroundColor { rgb }),
                Err(e) => return fail_json(e, cli.pretty),
            },
            ToolSubCmd::SwapColors => dispatch_one(AppCommand::SwapColors),
            ToolSubCmd::ResetColors => dispatch_one(AppCommand::ResetColors),
        },
        SubCmd::Paint(sub) => match sub {
            PaintSubCmd::Stroke {
                points,
                layer_id,
                eraser,
            } => match parse_points_list(&points) {
                Ok(pts) => dispatch_one(AppCommand::StrokeBrushPath {
                    layer_id,
                    points: pts,
                    eraser,
                }),
                Err(e) => return fail_json(e, cli.pretty),
            },
            PaintSubCmd::Fill {
                x,
                y,
                layer_id,
                tolerance,
                contiguous,
                grow_px,
                sample_all_layers,
                use_bg_color,
            } => dispatch_one(AppCommand::FloodFillAt {
                layer_id,
                x,
                y,
                tolerance,
                contiguous: Some(contiguous),
                grow_px,
                sample_all_layers: Some(sample_all_layers),
                use_bg_color: Some(use_bg_color),
            }),
            PaintSubCmd::Gradient {
                x0,
                y0,
                x1,
                y1,
                layer_id,
                kind,
                opacity,
            } => {
                let k: GradientKind = match parse_enum_snake(&kind, "gradient kind") {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::ApplyGradient {
                    layer_id,
                    start: [x0, y0],
                    end: [x1, y1],
                    kind: k,
                    repeat: GradientRepeat::None,
                    stops: None,
                    opacity_pct: opacity,
                    blend_mode: None,
                    reverse: false,
                    dither: true,
                })
            }
            PaintSubCmd::GradientSession { sub } => match build_gradient_session_command(sub) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            PaintSubCmd::Retouch { sub } => match build_retouch_command(sub) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            PaintSubCmd::Liquify {
                points,
                tool,
                radius,
                strength,
                density,
                twirl_rate,
                reconstruct_pct,
                mesh_density,
                strokes_json,
                layer_id,
                doc_id,
            } => match build_liquify_command(
                points,
                tool,
                radius,
                strength,
                density,
                twirl_rate,
                reconstruct_pct,
                mesh_density,
                strokes_json,
                layer_id,
                doc_id,
            ) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            PaintSubCmd::EditFill {
                doc_id,
                layer_id,
                kind,
                color,
                pattern_index,
                opacity_pct,
                blend_mode,
                preserve_transparency,
            } => match build_edit_fill_command(
                doc_id,
                layer_id,
                &kind,
                color,
                pattern_index,
                opacity_pct,
                &blend_mode,
                preserve_transparency,
            ) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
        },
        SubCmd::Vector(sub) => match sub {
            VectorSubCmd::Rect {
                x,
                y,
                width,
                height,
                radius,
                fill,
                stroke,
                stroke_width,
                name,
            } => {
                let fill_rgba = match fill.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                let stroke_rgba = match stroke.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                let kind = if radius.unwrap_or(0.0) > 0.0 {
                    ShapeKind::RoundedRect
                } else {
                    ShapeKind::Rectangle
                };
                dispatch_one(AppCommand::AddVectorShape {
                    layer_id: None,
                    name,
                    kind,
                    x,
                    y,
                    width,
                    height,
                    corner_radius: radius,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba,
                    stroke_rgba,
                    stroke_width,
                    opacity_pct: None,
                })
            }
            VectorSubCmd::Ellipse {
                x,
                y,
                width,
                height,
                fill,
                stroke,
                stroke_width,
                name,
            } => {
                let fill_rgba = match fill.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                let stroke_rgba = match stroke.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::AddVectorShape {
                    layer_id: None,
                    name,
                    kind: ShapeKind::Ellipse,
                    x,
                    y,
                    width,
                    height,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba,
                    stroke_rgba,
                    stroke_width,
                    opacity_pct: None,
                })
            }
            VectorSubCmd::Line {
                x0,
                y0,
                x1,
                y1,
                stroke,
                stroke_width,
                name,
            } => {
                let stroke_rgba = match stroke.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::AddVectorShape {
                    layer_id: None,
                    name,
                    kind: ShapeKind::Line,
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                    corner_radius: None,
                    sides: None,
                    inner_ratio: None,
                    fill_rgba: None,
                    stroke_rgba,
                    stroke_width: Some(stroke_width),
                    opacity_pct: None,
                })
            }
            VectorSubCmd::Polygon {
                x,
                y,
                width,
                height,
                sides,
                fill,
            } => {
                let fill_rgba = match fill.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::AddVectorShape {
                    layer_id: None,
                    name: None,
                    kind: ShapeKind::Polygon,
                    x,
                    y,
                    width,
                    height,
                    corner_radius: None,
                    sides: Some(sides),
                    inner_ratio: None,
                    fill_rgba,
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: None,
                })
            }
            VectorSubCmd::Star {
                x,
                y,
                width,
                height,
                points,
                inner_ratio,
                fill,
            } => {
                let fill_rgba = match fill.as_deref().map(parse_rgba_hex).transpose() {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::AddVectorShape {
                    layer_id: None,
                    name: None,
                    kind: ShapeKind::Star,
                    x,
                    y,
                    width,
                    height,
                    corner_radius: None,
                    sides: Some(points),
                    inner_ratio: Some(inner_ratio),
                    fill_rgba,
                    stroke_rgba: None,
                    stroke_width: None,
                    opacity_pct: None,
                })
            }
            VectorSubCmd::List { doc_id, layer_id } => IpcRequest::Query {
                query: AppQuery::VectorItems { doc_id, layer_id },
            },
            sub @ (VectorSubCmd::AddText { .. }
            | VectorSubCmd::UpdateText { .. }
            | VectorSubCmd::RasterizeText { .. }) => match build_vector_text_command(sub) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            other => match build_vector_path_op_command(other) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
        },
        SubCmd::Select(sub) => match sub {
            SelectSubCmd::All => dispatch_one(AppCommand::SelectAll),
            SelectSubCmd::Clear => dispatch_one(AppCommand::ClearSelection),
            SelectSubCmd::Reselect => dispatch_one(AppCommand::Reselect),
            SelectSubCmd::Invert => dispatch_one(AppCommand::InvertSelection),
            SelectSubCmd::Rect {
                x,
                y,
                width,
                height,
                feather,
            } => dispatch_one(AppCommand::SelectRect {
                x,
                y,
                width,
                height,
                op: Some(SelectionOp::Replace),
                feather_px: feather,
            }),
            SelectSubCmd::Ellipse {
                x,
                y,
                width,
                height,
                feather,
            } => dispatch_one(AppCommand::SelectEllipse {
                x,
                y,
                width,
                height,
                op: Some(SelectionOp::Replace),
                anti_alias: true,
                feather_px: feather,
            }),
            SelectSubCmd::Wand {
                x,
                y,
                tolerance,
                sample_all_layers,
            } => dispatch_one(AppCommand::SelectMagicWand {
                x,
                y,
                tolerance,
                contiguous: true,
                sample_all_layers,
                anti_alias: true,
                op: Some(SelectionOp::Replace),
            }),
            SelectSubCmd::Modify { op, radius } => {
                let mop: SelectionModifyOp = match parse_enum_snake(&op, "selection modify op") {
                    Ok(v) => v,
                    Err(e) => return fail_json(e, cli.pretty),
                };
                dispatch_one(AppCommand::ModifySelection {
                    op: mop,
                    radius_px: radius,
                })
            }
            SelectSubCmd::Stroke {
                doc_id,
                layer_id,
                width,
                color,
                position,
                opacity_pct,
                blend_mode,
            } => match build_stroke_selection_command(
                doc_id,
                layer_id,
                width,
                &color,
                &position,
                opacity_pct,
                &blend_mode,
            ) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            SelectSubCmd::Info { doc_id } => IpcRequest::Query {
                query: AppQuery::SelectionInfo { doc_id },
            },
        },
        SubCmd::Filter(sub) => match sub {
            FilterSubCmd::Preview { sub } => match build_filter_preview_command(sub) {
                Ok(cmd) => dispatch_one(cmd),
                Err(e) => return fail_json(e, cli.pretty),
            },
            other => {
                let spec = match other {
                    FilterSubCmd::Invert => FilterSpec::Invert,
                    FilterSubCmd::Desaturate => FilterSpec::Desaturate,
                    FilterSubCmd::AutoContrast => FilterSpec::AutoContrast,
                    FilterSubCmd::AutoLevels => FilterSpec::AutoLevels,
                    FilterSubCmd::AutoColor => FilterSpec::AutoColor,
                    FilterSubCmd::BrightnessContrast {
                        brightness,
                        contrast,
                    } => FilterSpec::BrightnessContrast {
                        brightness,
                        contrast,
                    },
                    FilterSubCmd::Hsl {
                        hue,
                        saturation,
                        lightness,
                    } => FilterSpec::Hsl {
                        hue_deg: hue,
                        saturation,
                        lightness,
                    },
                    FilterSubCmd::GaussianBlur { radius } => FilterSpec::GaussianBlur { radius },
                    FilterSubCmd::Sharpen { amount, radius } => {
                        FilterSpec::Sharpen { amount, radius }
                    }
                    FilterSubCmd::Threshold { level } => FilterSpec::Threshold { level },
                    FilterSubCmd::Posterize { levels } => FilterSpec::Posterize { levels },
                    FilterSubCmd::Preview { .. } => unreachable!(),
                };
                dispatch_one(AppCommand::ApplyFilter {
                    spec,
                    clip_to_selection: true,
                })
            }
        },
        SubCmd::Transform(sub) => match build_transform_command(sub) {
            Ok(cmd) => dispatch_one(cmd),
            Err(e) => return fail_json(e, cli.pretty),
        },
        SubCmd::History(sub) => match sub {
            HistorySubCmd::Undo => dispatch_one(AppCommand::Undo),
            HistorySubCmd::Redo => dispatch_one(AppCommand::Redo),
            HistorySubCmd::List { doc_id } => IpcRequest::Query {
                query: AppQuery::History { doc_id },
            },
        },
        SubCmd::Input(sub) => match sub {
            InputSubCmd::Down {
                x,
                y,
                shift,
                ctrl,
                alt,
            } => dispatch_one(AppCommand::CanvasPointerDown {
                pos: [x, y],
                button: PointerButton::Primary,
                shift,
                ctrl,
                alt,
                pressure: None,
            }),
            InputSubCmd::Move {
                x,
                y,
                shift,
                ctrl,
                alt,
            } => dispatch_one(AppCommand::CanvasPointerMove {
                pos: [x, y],
                shift,
                ctrl,
                alt,
                pressure: None,
            }),
            InputSubCmd::Up {
                x,
                y,
                shift,
                ctrl,
                alt,
            } => dispatch_one(AppCommand::CanvasPointerUp {
                pos: [x, y],
                button: PointerButton::Primary,
                shift,
                ctrl,
                alt,
            }),
            InputSubCmd::Click { x, y, alt } => {
                let cmds = vec![
                    AppCommand::CanvasPointerDown {
                        pos: [x, y],
                        button: PointerButton::Primary,
                        shift: false,
                        ctrl: false,
                        alt,
                        pressure: None,
                    },
                    AppCommand::CanvasPointerUp {
                        pos: [x, y],
                        button: PointerButton::Primary,
                        shift: false,
                        ctrl: false,
                        alt,
                    },
                ];
                return send_cmd_seq(&rt, &paths.socket_path, cmds, cli.pretty);
            }
            InputSubCmd::Drag {
                x0,
                y0,
                x1,
                y1,
                steps,
            } => {
                let n = steps.clamp(1, 256);
                let mut cmds = Vec::with_capacity((n as usize) + 2);
                cmds.push(AppCommand::CanvasPointerDown {
                    pos: [x0, y0],
                    button: PointerButton::Primary,
                    shift: false,
                    ctrl: false,
                    alt: false,
                    pressure: None,
                });
                for i in 1..n {
                    let t = i as f32 / n as f32;
                    cmds.push(AppCommand::CanvasPointerMove {
                        pos: [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t],
                        shift: false,
                        ctrl: false,
                        alt: false,
                        pressure: None,
                    });
                }
                cmds.push(AppCommand::CanvasPointerUp {
                    pos: [x1, y1],
                    button: PointerButton::Primary,
                    shift: false,
                    ctrl: false,
                    alt: false,
                });
                return send_cmd_seq(&rt, &paths.socket_path, cmds, cli.pretty);
            }
        },
        SubCmd::Ui(sub) => match sub {
            UiSubCmd::OpenDialog { name } => dispatch_one(AppCommand::SetWorkspaceUi {
                active_dialog: Some(Some(name)),
                show_tool_rail: None,
                show_toolbar: None,
                show_right_sidebar: None,
                show_statusbar: None,
                canvas_only_mode: None,
                pan_x_px: None,
                pan_y_px: None,
                rotation_cdeg: None,
                mirror_view: None,
            }),
            UiSubCmd::CloseDialog => dispatch_one(AppCommand::SetWorkspaceUi {
                active_dialog: Some(None),
                show_tool_rail: None,
                show_toolbar: None,
                show_right_sidebar: None,
                show_statusbar: None,
                canvas_only_mode: None,
                pan_x_px: None,
                pan_y_px: None,
                rotation_cdeg: None,
                mirror_view: None,
            }),
            UiSubCmd::Zoom { zoom_pct } => dispatch_one(AppCommand::SetZoom { zoom_pct }),
            UiSubCmd::Pan { x, y } => dispatch_one(AppCommand::SetWorkspaceUi {
                active_dialog: None,
                show_tool_rail: None,
                show_toolbar: None,
                show_right_sidebar: None,
                show_statusbar: None,
                canvas_only_mode: None,
                pan_x_px: Some(x),
                pan_y_px: Some(y),
                rotation_cdeg: None,
                mirror_view: None,
            }),
            UiSubCmd::RotateView { deg } => dispatch_one(AppCommand::SetWorkspaceUi {
                active_dialog: None,
                show_tool_rail: None,
                show_toolbar: None,
                show_right_sidebar: None,
                show_statusbar: None,
                canvas_only_mode: None,
                pan_x_px: None,
                pan_y_px: None,
                rotation_cdeg: Some((deg * 100.0).round() as i32),
                mirror_view: None,
            }),
            UiSubCmd::Mirror { enabled } => dispatch_one(AppCommand::SetWorkspaceUi {
                active_dialog: None,
                show_tool_rail: None,
                show_toolbar: None,
                show_right_sidebar: None,
                show_statusbar: None,
                canvas_only_mode: None,
                pan_x_px: None,
                pan_y_px: None,
                rotation_cdeg: None,
                mirror_view: Some(enabled),
            }),
            UiSubCmd::CanvasOnly { enabled } => dispatch_one(AppCommand::SetWorkspaceUi {
                active_dialog: None,
                show_tool_rail: None,
                show_toolbar: None,
                show_right_sidebar: None,
                show_statusbar: None,
                canvas_only_mode: Some(enabled),
                pan_x_px: None,
                pan_y_px: None,
                rotation_cdeg: None,
                mirror_view: None,
            }),
        },
        SubCmd::Probe(sub) => match sub {
            ProbeSubCmd::Pixel {
                x,
                y,
                doc_id,
                merged,
            } => IpcRequest::Query {
                query: AppQuery::SamplePixel {
                    doc_id,
                    x,
                    y,
                    merged,
                },
            },
            ProbeSubCmd::Histogram { doc_id } => IpcRequest::Query {
                query: AppQuery::Histogram { doc_id },
            },
        },
        SubCmd::Status => IpcRequest::Status,
        SubCmd::State => IpcRequest::Query {
            query: AppQuery::State,
        },
        SubCmd::Schema => IpcRequest::Query {
            query: AppQuery::Schema,
        },
        SubCmd::Inspect => IpcRequest::Debug {
            request: DebugRequest::Inspect,
        },
        SubCmd::UiTree => IpcRequest::Debug {
            request: DebugRequest::UiTree { timeout_ms: 3000 },
        },
        SubCmd::Screenshot => IpcRequest::Debug {
            request: DebugRequest::Screenshot(ScreenshotRequest {
                request_id: next_req_id("shot"),
                target_window: None,
                min_revision: None,
                min_generation: None,
                timeout_ms: 5000,
            }),
        },
        SubCmd::GuiAction { target, action } => IpcRequest::Debug {
            request: DebugRequest::GuiAction(GuiActionRequest {
                request_id: next_req_id("act"),
                target_id: target,
                action,
                timeout_ms: 3000,
            }),
        },
        SubCmd::Dispatch { json } => match serde_json::from_str::<AppCommand>(&json) {
            Ok(command) => dispatch_one(command),
            Err(err) => return fail_json(err.to_string(), cli.pretty),
        },
        SubCmd::Resize { width, height } => IpcRequest::Debug {
            request: DebugRequest::ResizeWindow(WindowResizeRequest {
                request_id: next_req_id("resize"),
                width,
                height,
                unit: ResizeUnit::Px,
                unmaximize: true,
                allow_below_min: false,
                timeout_ms: 3000,
            }),
        },
        SubCmd::WakeUp => IpcRequest::Debug {
            request: DebugRequest::WindowControl(WindowControlRequest {
                request_id: next_req_id("wake"),
                action: WindowControlAction::WakeUp,
                activation_token: None,
                timeout_ms: 3000,
            }),
        },
        SubCmd::Restore => IpcRequest::Debug {
            request: DebugRequest::WindowControl(WindowControlRequest {
                request_id: next_req_id("restore"),
                action: WindowControlAction::Restore,
                activation_token: None,
                timeout_ms: 3000,
            }),
        },
        SubCmd::Quit => IpcRequest::Quit,
    };

    match rt.block_on(send_once::<AppCommand, AppQuery, AppEvent>(
        &paths.socket_path,
        &req,
    )) {
        Ok(resp) => {
            if let Some(out_path) = out_png_path
                && let Ok(json_val) = serde_json::to_value(&resp)
                && let Some(b64) = json_val
                    .get("png_base64")
                    .or_else(|| json_val.get("payload").and_then(|p| p.get("png_base64")))
                    .or_else(|| json_val.get("result").and_then(|p| p.get("png_base64")))
                    .or_else(|| json_val.get("data").and_then(|p| p.get("png_base64")))
                    .and_then(|v| v.as_str())
                && let Ok(bytes) = decode_base64(b64)
            {
                if let Some(parent) = out_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(err) = std::fs::write(&out_path, bytes) {
                    return fail_json(format!("write thumbnail PNG failed: {err}"), cli.pretty);
                }
            }
            let failed = matches!(&resp, IpcResponse::Command { response } if !response.ok);
            let _ = print_ipc_response(&resp, cli.pretty);
            if failed {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(err) => fail_json(err, cli.pretty),
    }
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(format!("invalid base64 byte: {b}")),
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err("invalid base64 length".to_owned());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_subcommands_parse_cleanly_for_agent_workflows() {
        let doc_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "--profile",
            "dev",
            "doc",
            "new",
            "--title",
            "AgentCanvas",
            "--width",
            "512",
            "--height",
            "512",
            "--bg-hex",
            "#ffffff",
        ])
        .expect("parse doc new");
        assert!(matches!(doc_cli.cmd, SubCmd::Doc(DocSubCmd::New { .. })));

        let stroke_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "stroke",
            "10,10 100,120 220,120",
        ])
        .expect("parse paint stroke");
        assert!(matches!(
            stroke_cli.cmd,
            SubCmd::Paint(PaintSubCmd::Stroke { .. })
        ));

        let drag_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "input",
            "drag",
            "--x0",
            "16",
            "--y0",
            "16",
            "--x1",
            "128",
            "--y1",
            "96",
            "--steps",
            "12",
        ])
        .expect("parse input drag");
        assert!(matches!(
            drag_cli.cmd,
            SubCmd::Input(InputSubCmd::Drag { steps: 12, .. })
        ));

        let probe_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "probe",
            "pixel",
            "--x",
            "32",
            "--y",
            "32",
        ])
        .expect("parse probe pixel");
        assert!(matches!(
            probe_cli.cmd,
            SubCmd::Probe(ProbeSubCmd::Pixel { x: 32, y: 32, .. })
        ));

        for argv in [
            vec!["photon-painter-ctl", "doc", "crop-selection"],
            vec!["photon-painter-ctl", "doc", "trim"],
            vec!["photon-painter-ctl", "doc", "duplicate", "--title", "Dup"],
            vec!["photon-painter-ctl", "layer", "clear"],
            vec!["photon-painter-ctl", "layer", "fill", "--rgba", "#112233ff"],
            vec!["photon-painter-ctl", "select", "reselect"],
            vec![
                "photon-painter-ctl",
                "paint",
                "fill",
                "--x",
                "4",
                "--y",
                "8",
                "--grow-px",
                "1",
                "--sample-all-layers",
                "--use-bg-color",
            ],
        ] {
            Cli::try_parse_from(argv).expect("parse new typed subcommand");
        }
    }

    #[test]
    fn hex_and_points_parsers_validate_inputs() {
        assert_eq!(parse_rgb_hex("#ff3366").unwrap(), [0xff, 0x33, 0x66]);
        assert_eq!(
            parse_rgba_hex("#11223380").unwrap(),
            [0x11, 0x22, 0x33, 0x80]
        );
        assert_eq!(
            parse_points_list("0,0 32.5,64").unwrap(),
            vec![[0.0, 0.0], [32.5, 64.0]]
        );
        assert_eq!(
            parse_stroke_points_list("0,0 32.5,64@0.5").unwrap(),
            vec![
                StrokePoint::new(0.0, 0.0),
                StrokePoint {
                    x: 32.5,
                    y: 64.0,
                    pressure: 0.5,
                }
            ]
        );
    }

    #[test]
    fn retouch_subcommands_parse_and_build_protocol_commands() {
        let clone_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "retouch",
            "clone",
            "10,12 20,24@0.8",
            "--source-x",
            "5",
            "--source-y",
            "6",
            "--aligned",
            "false",
            "--sample-all-layers",
            "--radius",
            "8",
            "--hardness",
            "0.75",
            "--opacity",
            "0.9",
            "--flow",
            "0.5",
        ])
        .expect("parse paint retouch clone");
        match clone_cli.cmd {
            SubCmd::Paint(PaintSubCmd::Retouch { sub }) => {
                let cmd = build_retouch_command(sub).expect("build clone cmd");
                assert!(matches!(
                    cmd,
                    AppCommand::RetouchStroke {
                        op: RetouchOpKind::CloneStamp,
                        source_x: Some(5.0),
                        source_y: Some(6.0),
                        aligned: Some(false),
                        sample_all_layers: Some(true),
                        radius: Some(8.0),
                        ..
                    }
                ));
            }
            _ => panic!("expected PaintSubCmd::Retouch"),
        }

        let heal_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "retouch",
            "heal",
            "30,30",
            "--source-x",
            "10",
            "--source-y",
            "10",
            "--radius",
            "6",
        ])
        .expect("parse paint retouch heal");
        match heal_cli.cmd {
            SubCmd::Paint(PaintSubCmd::Retouch { sub }) => {
                let cmd = build_retouch_command(sub).expect("build heal cmd");
                assert!(matches!(
                    cmd,
                    AppCommand::RetouchStroke {
                        op: RetouchOpKind::HealingBrush,
                        source_x: Some(10.0),
                        source_y: Some(10.0),
                        ..
                    }
                ));
            }
            _ => panic!("expected PaintSubCmd::Retouch"),
        }

        let spot_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "retouch",
            "spot-heal",
            "15,15 20,20",
            "--radius",
            "4",
        ])
        .expect("parse paint retouch spot-heal");
        match spot_cli.cmd {
            SubCmd::Paint(PaintSubCmd::Retouch { sub }) => {
                let cmd = build_retouch_command(sub).expect("build spot-heal cmd");
                assert!(matches!(
                    cmd,
                    AppCommand::RetouchStroke {
                        op: RetouchOpKind::SpotHeal,
                        radius: Some(4.0),
                        ..
                    }
                ));
            }
            _ => panic!("expected PaintSubCmd::Retouch"),
        }

        let blur_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "retouch",
            "blur",
            "4,4 16,4",
            "--mode",
            "smudge",
            "--strength",
            "0.7",
        ])
        .expect("parse paint retouch blur");
        match blur_cli.cmd {
            SubCmd::Paint(PaintSubCmd::Retouch { sub }) => {
                let cmd = build_retouch_command(sub).expect("build blur cmd");
                assert!(matches!(
                    cmd,
                    AppCommand::RetouchStroke {
                        op: RetouchOpKind::Smudge,
                        blur_mode: Some(RetouchBlurMode::Smudge),
                        strength: Some(0.7),
                        ..
                    }
                ));
            }
            _ => panic!("expected PaintSubCmd::Retouch"),
        }

        let dodge_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "retouch",
            "dodge",
            "20,20",
            "--mode",
            "sponge-saturate",
            "--range",
            "highlights",
            "--exposure",
            "0.6",
        ])
        .expect("parse paint retouch dodge");
        match dodge_cli.cmd {
            SubCmd::Paint(PaintSubCmd::Retouch { sub }) => {
                let cmd = build_retouch_command(sub).expect("build dodge cmd");
                assert!(matches!(
                    cmd,
                    AppCommand::RetouchStroke {
                        op: RetouchOpKind::SpongeSaturate,
                        dodge_mode: Some(RetouchDodgeMode::SpongeSaturate),
                        tone_range: Some(RetouchToneRange::Highlights),
                        exposure: Some(0.6),
                        ..
                    }
                ));
            }
            _ => panic!("expected PaintSubCmd::Retouch"),
        }
    }

    #[test]
    fn parses_paint_liquify_and_transform_session_subcommands() {
        let liq_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "liquify",
            "20,20 40,20",
            "--tool",
            "twirl-cw",
            "--radius",
            "16",
            "--strength",
            "85",
            "--density",
            "70",
            "--twirl-rate",
            "60",
            "--mesh-density",
            "65",
        ])
        .expect("parse paint liquify");
        match liq_cli.cmd {
            SubCmd::Paint(PaintSubCmd::Liquify {
                points,
                tool,
                radius,
                strength,
                density,
                twirl_rate,
                reconstruct_pct,
                mesh_density,
                strokes_json,
                layer_id,
                doc_id,
            }) => {
                let cmd = build_liquify_command(
                    points,
                    tool,
                    radius,
                    strength,
                    density,
                    twirl_rate,
                    reconstruct_pct,
                    mesh_density,
                    strokes_json,
                    layer_id,
                    doc_id,
                )
                .expect("build liquify cmd");
                match cmd {
                    AppCommand::ApplyLiquify {
                        strokes,
                        mesh_density,
                        ..
                    } => {
                        assert_eq!(mesh_density, Some(65));
                        assert_eq!(strokes.len(), 1);
                        assert_eq!(strokes[0].tool, LiquifyOpKind::TwirlCw);
                        assert_eq!(strokes[0].points.len(), 2);
                        assert_eq!(strokes[0].radius, 16.0);
                        assert_eq!(strokes[0].strength, 85.0);
                        assert_eq!(strokes[0].density, 70.0);
                        assert_eq!(strokes[0].twirl_rate, 60.0);
                    }
                    _ => panic!("expected ApplyLiquify"),
                }
            }
            _ => panic!("expected PaintSubCmd::Liquify"),
        }

        let begin_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "transform",
            "begin",
            "--mode",
            "perspective",
            "--layer-id",
            "2",
        ])
        .expect("parse transform begin");
        match begin_cli.cmd {
            SubCmd::Transform(sub) => {
                let cmd = build_transform_command(sub).expect("build begin");
                assert!(matches!(
                    cmd,
                    AppCommand::BeginTransform {
                        layer_id: Some(2),
                        mode: CoreTransformMode::Perspective,
                        ..
                    }
                ));
            }
            _ => panic!("expected SubCmd::Transform"),
        }

        let upd_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "transform",
            "update",
            "--dx",
            "-12.5",
            "--dy",
            "20",
            "--scale-x",
            "1.5",
            "--scale-y",
            "0.75",
            "--angle-deg",
            "-30",
            "--quad",
            "0,0 100,0 90,100 10,100",
            "--mode",
            "distort",
        ])
        .expect("parse transform update");
        match upd_cli.cmd {
            SubCmd::Transform(sub) => {
                let cmd = build_transform_command(sub).expect("build update");
                assert!(matches!(
                    cmd,
                    AppCommand::UpdateTransform {
                        dx: -12.5,
                        dy: 20.0,
                        scale_x: 1.5,
                        scale_y: 0.75,
                        angle_deg: -30.0,
                        quad_corners: Some([
                            [0.0, 0.0],
                            [100.0, 0.0],
                            [90.0, 100.0],
                            [10.0, 100.0]
                        ]),
                        mode: Some(CoreTransformMode::Distort),
                        ..
                    }
                ));
            }
            _ => panic!("expected SubCmd::Transform"),
        }

        let commit_cli = Cli::try_parse_from(["photon-painter-ctl", "transform", "commit"])
            .expect("parse transform commit");
        match commit_cli.cmd {
            SubCmd::Transform(sub) => {
                let cmd = build_transform_command(sub).expect("build commit");
                assert!(matches!(cmd, AppCommand::CommitTransform { doc_id: None }));
            }
            _ => panic!("expected SubCmd::Transform"),
        }

        let cancel_cli =
            Cli::try_parse_from(["photon-painter-ctl", "transform", "cancel", "--doc-id", "7"])
                .expect("parse transform cancel");
        match cancel_cli.cmd {
            SubCmd::Transform(sub) => {
                let cmd = build_transform_command(sub).expect("build cancel");
                assert!(matches!(
                    cmd,
                    AppCommand::CancelTransform { doc_id: Some(7) }
                ));
            }
            _ => panic!("expected SubCmd::Transform"),
        }
    }

    #[test]
    fn parse_filter_preview_cli_subcommands() {
        let begin_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "filter",
            "preview",
            "begin",
            "--doc-id",
            "3",
            "--layer-id",
            "5",
            "--apply-target",
            "all_layers",
        ])
        .expect("parse filter preview begin");
        match begin_cli.cmd {
            SubCmd::Filter(FilterSubCmd::Preview { sub }) => {
                let cmd = build_filter_preview_command(sub).expect("build begin");
                assert!(matches!(
                    cmd,
                    AppCommand::BeginFilterPreview {
                        doc_id: Some(3),
                        layer_id: Some(5),
                        apply_target: Some(CoreFilterTarget::AllLayers),
                    }
                ));
            }
            _ => panic!("expected FilterSubCmd::Preview"),
        }

        let upd_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "filter",
            "preview",
            "update",
            "--channel",
            "red",
            "brightness-contrast",
            "--brightness",
            "-15",
            "--contrast",
            "25",
        ])
        .expect("parse filter preview update");
        match upd_cli.cmd {
            SubCmd::Filter(FilterSubCmd::Preview { sub }) => {
                let cmd = build_filter_preview_command(sub).expect("build update");
                assert!(matches!(
                    cmd,
                    AppCommand::UpdateFilterPreview {
                        doc_id: None,
                        spec: FilterSpec::BrightnessContrast {
                            brightness,
                            contrast,
                        },
                        channel: Some(CoreChannelTarget::Red),
                    } if (brightness + 15.0).abs() < 1e-6 && (contrast - 25.0).abs() < 1e-6
                ));
            }
            _ => panic!("expected FilterSubCmd::Preview"),
        }

        let upd_json_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "filter",
            "preview",
            "update",
            "--spec-json",
            r#"{"kind":"gaussian_blur","radius":4.5}"#,
        ])
        .expect("parse filter preview update --spec-json");
        match upd_json_cli.cmd {
            SubCmd::Filter(FilterSubCmd::Preview { sub }) => {
                let cmd = build_filter_preview_command(sub).expect("build update json");
                assert!(matches!(
                    cmd,
                    AppCommand::UpdateFilterPreview {
                        spec: FilterSpec::GaussianBlur { radius },
                        channel: None,
                        ..
                    } if (radius - 4.5).abs() < 1e-6
                ));
            }
            _ => panic!("expected FilterSubCmd::Preview"),
        }

        let commit_cli = Cli::try_parse_from(["photon-painter-ctl", "filter", "preview", "commit"])
            .expect("parse filter preview commit");
        match commit_cli.cmd {
            SubCmd::Filter(FilterSubCmd::Preview { sub }) => {
                let cmd = build_filter_preview_command(sub).expect("build commit");
                assert!(matches!(
                    cmd,
                    AppCommand::CommitFilterPreview { doc_id: None }
                ));
            }
            _ => panic!("expected FilterSubCmd::Preview"),
        }

        let cancel_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "filter",
            "preview",
            "cancel",
            "--doc-id",
            "9",
        ])
        .expect("parse filter preview cancel");
        match cancel_cli.cmd {
            SubCmd::Filter(FilterSubCmd::Preview { sub }) => {
                let cmd = build_filter_preview_command(sub).expect("build cancel");
                assert!(matches!(
                    cmd,
                    AppCommand::CancelFilterPreview { doc_id: Some(9) }
                ));
            }
            _ => panic!("expected FilterSubCmd::Preview"),
        }
    }

    #[test]
    fn parse_gradient_session_cli_subcommands() {
        let begin_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "gradient-session",
            "begin",
            "--doc-id",
            "2",
            "--layer-id",
            "4",
            "--x0",
            "-10",
            "--y0",
            "5",
            "--x1",
            "100",
            "--y1",
            "200",
            "--kind",
            "radial",
            "--repeat",
            "alternating",
            "--opacity",
            "75",
            "--reverse",
            "--no-dither",
        ])
        .expect("parse gradient-session begin");
        match begin_cli.cmd {
            SubCmd::Paint(PaintSubCmd::GradientSession { sub }) => {
                let cmd = build_gradient_session_command(sub).expect("build begin");
                assert!(matches!(
                    cmd,
                    AppCommand::BeginGradient {
                        doc_id: Some(2),
                        layer_id: Some(4),
                        params: GradientParams {
                            start: [-10.0, 5.0],
                            end: [100.0, 200.0],
                            kind: GradientKind::Radial,
                            repeat: GradientRepeat::Alternating,
                            reverse: true,
                            dither: false,
                            opacity,
                            ..
                        },
                    } if (opacity - 0.75).abs() < 1e-6
                ));
            }
            _ => panic!("expected PaintSubCmd::GradientSession"),
        }

        let upd_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "gradient-session",
            "update",
            "--x0",
            "0",
            "--y0",
            "0",
            "--x1",
            "50",
            "--y1",
            "50",
            "--stops-json",
            r#"[{"pos":0.0,"color":[255,0,0],"alpha":1.0},{"pos":1.0,"color":[0,255,0],"alpha":0.5}]"#,
        ])
        .expect("parse gradient-session update");
        match upd_cli.cmd {
            SubCmd::Paint(PaintSubCmd::GradientSession { sub }) => {
                let cmd = build_gradient_session_command(sub).expect("build update");
                match cmd {
                    AppCommand::UpdateGradient {
                        doc_id: None,
                        params,
                    } => {
                        assert_eq!(params.stops.len(), 2);
                        assert_eq!(params.stops[0].color, [255, 0, 0]);
                        assert_eq!(params.stops[1].color, [0, 255, 0]);
                    }
                    other => panic!("unexpected command: {other:?}"),
                }
            }
            _ => panic!("expected PaintSubCmd::GradientSession"),
        }

        let commit_cli =
            Cli::try_parse_from(["photon-painter-ctl", "paint", "gradient-session", "commit"])
                .expect("parse gradient-session commit");
        match commit_cli.cmd {
            SubCmd::Paint(PaintSubCmd::GradientSession { sub }) => {
                let cmd = build_gradient_session_command(sub).expect("build commit");
                assert!(matches!(cmd, AppCommand::CommitGradient { doc_id: None }));
            }
            _ => panic!("expected PaintSubCmd::GradientSession"),
        }

        let cancel_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "gradient-session",
            "cancel",
            "--doc-id",
            "8",
        ])
        .expect("parse gradient-session cancel");
        match cancel_cli.cmd {
            SubCmd::Paint(PaintSubCmd::GradientSession { sub }) => {
                let cmd = build_gradient_session_command(sub).expect("build cancel");
                assert!(matches!(
                    cmd,
                    AppCommand::CancelGradient { doc_id: Some(8) }
                ));
            }
            _ => panic!("expected PaintSubCmd::GradientSession"),
        }
    }

    #[test]
    fn parse_crop_session_and_layer_style_preview_cli_subcommands() {
        let crop_begin = Cli::try_parse_from([
            "photon-painter-ctl",
            "doc",
            "crop-session",
            "begin",
            "--doc-id",
            "3",
            "--x",
            "-4",
            "--y",
            "10",
            "--width",
            "120",
            "--height",
            "80",
            "--delete-cropped-pixels",
        ])
        .expect("parse crop-session begin");
        match crop_begin.cmd {
            SubCmd::Doc(DocSubCmd::CropSession { sub }) => {
                assert!(matches!(
                    build_crop_session_command(sub),
                    AppCommand::BeginCrop {
                        doc_id: Some(3),
                        x: Some(-4),
                        y: Some(10),
                        width: Some(120),
                        height: Some(80),
                        delete_cropped_pixels: true,
                    }
                ));
            }
            _ => panic!("expected DocSubCmd::CropSession"),
        }

        let crop_update = Cli::try_parse_from([
            "photon-painter-ctl",
            "doc",
            "crop-session",
            "update",
            "--x",
            "2",
            "--y",
            "4",
            "--width",
            "64",
            "--height",
            "64",
            "--angle-deg",
            "-12.5",
            "--delete-cropped-pixels",
            "false",
        ])
        .expect("parse crop-session update");
        match crop_update.cmd {
            SubCmd::Doc(DocSubCmd::CropSession { sub }) => {
                assert!(matches!(
                    build_crop_session_command(sub),
                    AppCommand::UpdateCrop {
                        doc_id: None,
                        x: Some(2),
                        y: Some(4),
                        width: Some(64),
                        height: Some(64),
                        angle_deg: Some(a),
                        delete_cropped_pixels: Some(false),
                    } if (a - (-12.5)).abs() < 1e-6
                ));
            }
            _ => panic!("expected DocSubCmd::CropSession"),
        }

        let crop_commit =
            Cli::try_parse_from(["photon-painter-ctl", "doc", "crop-session", "commit"])
                .expect("parse crop-session commit");
        match crop_commit.cmd {
            SubCmd::Doc(DocSubCmd::CropSession { sub }) => {
                assert!(matches!(
                    build_crop_session_command(sub),
                    AppCommand::CommitCrop { doc_id: None }
                ));
            }
            _ => panic!("expected DocSubCmd::CropSession"),
        }

        let crop_cancel = Cli::try_parse_from([
            "photon-painter-ctl",
            "doc",
            "crop-session",
            "cancel",
            "--doc-id",
            "5",
        ])
        .expect("parse crop-session cancel");
        match crop_cancel.cmd {
            SubCmd::Doc(DocSubCmd::CropSession { sub }) => {
                assert!(matches!(
                    build_crop_session_command(sub),
                    AppCommand::CancelCrop { doc_id: Some(5) }
                ));
            }
            _ => panic!("expected DocSubCmd::CropSession"),
        }

        let fx_begin = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "style-preview",
            "begin",
            "--doc-id",
            "2",
            "--layer-id",
            "9",
        ])
        .expect("parse style-preview begin");
        match fx_begin.cmd {
            SubCmd::Layer(LayerSubCmd::StylePreview { sub }) => {
                let cmd = build_layer_style_preview_command(sub).expect("build fx begin");
                assert!(matches!(
                    cmd,
                    AppCommand::BeginLayerStylePreview {
                        doc_id: Some(2),
                        layer_id: Some(9),
                    }
                ));
            }
            _ => panic!("expected LayerSubCmd::StylePreview"),
        }

        let fx_update_flags = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "style-preview",
            "update",
            "--drop-shadow",
            "--drop-shadow-color",
            "#112233",
            "--drop-shadow-opacity",
            "80",
            "--drop-shadow-angle",
            "-45",
            "--drop-shadow-distance",
            "12",
            "--drop-shadow-size",
            "6",
            "--drop-shadow-blend-mode",
            "normal",
        ])
        .expect("parse style-preview update flags");
        match fx_update_flags.cmd {
            SubCmd::Layer(LayerSubCmd::StylePreview { sub }) => {
                let cmd = build_layer_style_preview_command(sub).expect("build fx update flags");
                match cmd {
                    AppCommand::UpdateLayerStylePreview {
                        doc_id: None,
                        style: Some(s),
                    } => {
                        assert!(s.drop_shadow.enabled);
                        assert_eq!(s.drop_shadow.color, [0x11, 0x22, 0x33]);
                        assert_eq!(s.drop_shadow.opacity_pct, 80);
                        assert_eq!(s.drop_shadow.angle_deg, -45);
                        assert_eq!(s.drop_shadow.distance_px, 12);
                        assert_eq!(s.drop_shadow.size_px, 6);
                        assert_eq!(s.drop_shadow.blend_mode, BlendMode::Normal);
                    }
                    other => panic!("unexpected command: {other:?}"),
                }
            }
            _ => panic!("expected LayerSubCmd::StylePreview"),
        }

        let fx_update_json = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "style-preview",
            "update",
            "--style-json",
            r#"{"stroke":{"enabled":true,"color":[255,0,0],"opacity_pct":100,"size_px":4,"position":"outside","blend_mode":"normal"}}"#,
        ])
        .expect("parse style-preview update json");
        match fx_update_json.cmd {
            SubCmd::Layer(LayerSubCmd::StylePreview { sub }) => {
                let cmd = build_layer_style_preview_command(sub).expect("build fx update json");
                match cmd {
                    AppCommand::UpdateLayerStylePreview {
                        doc_id: None,
                        style: Some(s),
                    } => {
                        assert!(s.stroke.enabled);
                        assert_eq!(s.stroke.color, [255, 0, 0]);
                        assert_eq!(s.stroke.size_px, 4);
                    }
                    other => panic!("unexpected command: {other:?}"),
                }
            }
            _ => panic!("expected LayerSubCmd::StylePreview"),
        }

        let fx_update_clear = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "style-preview",
            "update",
            "--clear",
        ])
        .expect("parse style-preview update clear");
        match fx_update_clear.cmd {
            SubCmd::Layer(LayerSubCmd::StylePreview { sub }) => {
                let cmd = build_layer_style_preview_command(sub).expect("build fx update clear");
                assert!(matches!(
                    cmd,
                    AppCommand::UpdateLayerStylePreview {
                        doc_id: None,
                        style: None,
                    }
                ));
            }
            _ => panic!("expected LayerSubCmd::StylePreview"),
        }

        let fx_commit =
            Cli::try_parse_from(["photon-painter-ctl", "layer", "style-preview", "commit"])
                .expect("parse style-preview commit");
        match fx_commit.cmd {
            SubCmd::Layer(LayerSubCmd::StylePreview { sub }) => {
                let cmd = build_layer_style_preview_command(sub).expect("build fx commit");
                assert!(matches!(
                    cmd,
                    AppCommand::CommitLayerStylePreview { doc_id: None }
                ));
            }
            _ => panic!("expected LayerSubCmd::StylePreview"),
        }

        let fx_cancel = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "style-preview",
            "cancel",
            "--doc-id",
            "6",
        ])
        .expect("parse style-preview cancel");
        match fx_cancel.cmd {
            SubCmd::Layer(LayerSubCmd::StylePreview { sub }) => {
                let cmd = build_layer_style_preview_command(sub).expect("build fx cancel");
                assert!(matches!(
                    cmd,
                    AppCommand::CancelLayerStylePreview { doc_id: Some(6) }
                ));
            }
            _ => panic!("expected LayerSubCmd::StylePreview"),
        }
    }

    #[test]
    fn parse_vector_path_ops_cli_subcommands() {
        let bool_cmd = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "boolean",
            "--doc-id",
            "2",
            "--layer-id",
            "7",
            "--items",
            "10,11",
            "--op",
            "subtract",
        ])
        .expect("parse vector boolean");
        match bool_cmd.cmd {
            SubCmd::Vector(sub) => {
                let cmd = build_vector_path_op_command(sub).expect("build boolean");
                assert!(matches!(
                    cmd,
                    AppCommand::BooleanVectorPaths {
                        doc_id: Some(2),
                        layer_id: Some(7),
                        item_ids,
                        op: CoreBooleanPathOp::Subtract,
                    } if item_ids == vec![10, 11]
                ));
            }
            _ => panic!("expected SubCmd::Vector"),
        }

        let expand_cmd = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "expand-stroke",
            "--item",
            "42",
        ])
        .expect("parse vector expand-stroke");
        match expand_cmd.cmd {
            SubCmd::Vector(sub) => {
                let cmd = build_vector_path_op_command(sub).expect("build expand-stroke");
                assert!(matches!(
                    cmd,
                    AppCommand::ExpandVectorStroke {
                        doc_id: None,
                        layer_id: None,
                        item_id: 42,
                    }
                ));
            }
            _ => panic!("expected SubCmd::Vector"),
        }

        let offset_cmd = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "offset-path",
            "--item",
            "5",
            "--offset",
            "-6.5",
        ])
        .expect("parse vector offset-path");
        match offset_cmd.cmd {
            SubCmd::Vector(sub) => {
                let cmd = build_vector_path_op_command(sub).expect("build offset-path");
                assert!(matches!(
                    cmd,
                    AppCommand::OffsetVectorPath {
                        doc_id: None,
                        layer_id: None,
                        item_id: 5,
                        offset_px,
                    } if (offset_px - (-6.5)).abs() < 1e-6
                ));
            }
            _ => panic!("expected SubCmd::Vector"),
        }

        let join_cmd = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "join",
            "--items",
            "1",
            "2",
            "--layer-id",
            "4",
        ])
        .expect("parse vector join");
        match join_cmd.cmd {
            SubCmd::Vector(sub) => {
                let cmd = build_vector_path_op_command(sub).expect("build join");
                assert!(matches!(
                    cmd,
                    AppCommand::JoinVectorPaths {
                        doc_id: None,
                        layer_id: Some(4),
                        item_ids,
                    } if item_ids == vec![1, 2]
                ));
            }
            _ => panic!("expected SubCmd::Vector"),
        }

        let cut_cmd = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "cut",
            "--doc-id",
            "3",
            "--item",
            "9",
            "--node-idx",
            "2",
        ])
        .expect("parse vector cut");
        match cut_cmd.cmd {
            SubCmd::Vector(sub) => {
                let cmd = build_vector_path_op_command(sub).expect("build cut");
                assert!(matches!(
                    cmd,
                    AppCommand::CutVectorPath {
                        doc_id: Some(3),
                        layer_id: None,
                        item_id: 9,
                        node_idx: 2,
                    }
                ));
            }
            _ => panic!("expected SubCmd::Vector"),
        }
    }

    #[test]
    fn wave6_edit_fill_stroke_selection_transform_each_align_distribute_cli_tests() {
        let ef_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "paint",
            "edit-fill",
            "--kind",
            "color",
            "--color",
            "#112233ff",
            "--opacity-pct",
            "75",
            "--blend-mode",
            "multiply",
            "--preserve-transparency",
        ])
        .expect("parse paint edit-fill");
        match ef_cli.cmd {
            SubCmd::Paint(PaintSubCmd::EditFill {
                doc_id,
                layer_id,
                kind,
                color,
                pattern_index,
                opacity_pct,
                blend_mode,
                preserve_transparency,
            }) => {
                let cmd = build_edit_fill_command(
                    doc_id,
                    layer_id,
                    &kind,
                    color,
                    pattern_index,
                    opacity_pct,
                    &blend_mode,
                    preserve_transparency,
                )
                .expect("build edit_fill");
                assert!(matches!(
                    cmd,
                    AppCommand::EditFill {
                        kind: CoreEditFillKind::Color,
                        color: Some([0x11, 0x22, 0x33, 0xff]),
                        blend_mode: BlendMode::Multiply,
                        preserve_transparency: true,
                        ..
                    }
                ));
            }
            _ => panic!("expected PaintSubCmd::EditFill"),
        }

        let ss_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "select",
            "stroke",
            "--width",
            "4",
            "--color",
            "#ff0080",
            "--position",
            "inside",
            "--opacity-pct",
            "80",
        ])
        .expect("parse select stroke");
        match ss_cli.cmd {
            SubCmd::Select(SelectSubCmd::Stroke {
                doc_id,
                layer_id,
                width,
                color,
                position,
                opacity_pct,
                blend_mode,
            }) => {
                let cmd = build_stroke_selection_command(
                    doc_id,
                    layer_id,
                    width,
                    &color,
                    &position,
                    opacity_pct,
                    &blend_mode,
                )
                .expect("build stroke_selection");
                assert!(matches!(
                    cmd,
                    AppCommand::StrokeSelection {
                        width_px,
                        color: [0xff, 0x00, 0x80, 0xff],
                        position: CoreStrokePosition::Inside,
                        ..
                    } if (width_px - 4.0).abs() < 1e-4
                ));
            }
            _ => panic!("expected SelectSubCmd::Stroke"),
        }

        let te_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "transform-each",
            "--scale-x",
            "120",
            "--scale-y",
            "80",
            "--rotate-deg",
            "-15",
            "--move-x",
            "12",
            "--move-y",
            "-6",
            "--reflect-h",
            "--copy",
        ])
        .expect("parse layer transform-each");
        assert!(matches!(
            te_cli.cmd,
            SubCmd::Layer(LayerSubCmd::TransformEach {
                reflect_h: true,
                reflect_v: false,
                copy: true,
                ..
            })
        ));

        let al_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "align",
            "--layer-ids",
            "2,3,4",
            "--edge",
            "center-h",
            "--align-to-canvas",
        ])
        .expect("parse layer align");
        match al_cli.cmd {
            SubCmd::Layer(LayerSubCmd::Align {
                doc_id,
                layer_ids,
                edge,
                align_to_canvas,
            }) => {
                let cmd = build_align_layers_command(doc_id, layer_ids, &edge, align_to_canvas)
                    .expect("build align_layers");
                assert!(matches!(
                    cmd,
                    AppCommand::AlignLayers {
                        layer_ids,
                        edge: CoreAlignEdge::CenterH,
                        align_to_canvas: true,
                        ..
                    } if layer_ids == vec![2, 3, 4]
                ));
            }
            _ => panic!("expected LayerSubCmd::Align"),
        }

        let dist_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "distribute",
            "--layer-ids",
            "2,3,4",
            "--mode",
            "spacing-h",
        ])
        .expect("parse layer distribute");
        match dist_cli.cmd {
            SubCmd::Layer(LayerSubCmd::Distribute {
                doc_id,
                layer_ids,
                mode,
                align_to_canvas,
            }) => {
                let cmd =
                    build_distribute_layers_command(doc_id, layer_ids, &mode, align_to_canvas)
                        .expect("build distribute_layers");
                assert!(matches!(
                    cmd,
                    AppCommand::DistributeLayers {
                        layer_ids,
                        mode: CoreDistributeMode::SpacingH,
                        align_to_canvas: false,
                        ..
                    } if layer_ids == vec![2, 3, 4]
                ));
            }
            _ => panic!("expected LayerSubCmd::Distribute"),
        }
    }

    #[test]
    fn parses_vector_text_commands() {
        let add_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "add-text",
            "--content",
            "Hello Photon",
            "--font-key",
            "roboto",
            "--font-size",
            "48",
            "--bold",
            "--align",
            "center",
            "--x",
            "12.5",
            "--y",
            "-4.0",
            "--rotation-deg",
            "15",
            "--fill",
            "#ff2200",
            "--stroke",
            "#000000",
            "--stroke-width",
            "2",
        ])
        .expect("parse vector add-text");
        match add_cli.cmd {
            SubCmd::Vector(sub @ VectorSubCmd::AddText { .. }) => {
                let cmd = build_vector_text_command(sub).expect("build add_vector_text");
                assert!(matches!(
                    cmd,
                    AppCommand::AddVectorText {
                        content,
                        font_key,
                        font_size,
                        bold: true,
                        italic: false,
                        align: CoreTextAlign::Center,
                        x,
                        y,
                        rotation_deg: Some(rot),
                        fill: Some([0xff, 0x22, 0x00, 0xff]),
                        stroke: Some([0x00, 0x00, 0x00, 0xff]),
                        stroke_width: Some(sw),
                        ..
                    } if content == "Hello Photon"
                        && font_key == "roboto"
                        && (font_size - 48.0).abs() < 1e-4
                        && (x - 12.5).abs() < 1e-4
                        && (y - (-4.0)).abs() < 1e-4
                        && (rot - 15.0).abs() < 1e-4
                        && (sw - 2.0).abs() < 1e-4
                ));
            }
            _ => panic!("expected VectorSubCmd::AddText"),
        }

        let upd_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "update-text",
            "--item-id",
            "7",
            "--content",
            "Updated",
            "--align",
            "right",
            "--clear-stroke",
        ])
        .expect("parse vector update-text");
        match upd_cli.cmd {
            SubCmd::Vector(sub @ VectorSubCmd::UpdateText { .. }) => {
                let cmd = build_vector_text_command(sub).expect("build update_vector_text");
                assert!(matches!(
                    cmd,
                    AppCommand::UpdateVectorText {
                        item_id: 7,
                        content: Some(c),
                        align: Some(CoreTextAlign::Right),
                        stroke: Some(None),
                        ..
                    } if c == "Updated"
                ));
            }
            _ => panic!("expected VectorSubCmd::UpdateText"),
        }

        let rast_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "vector",
            "rasterize-text",
            "--doc-id",
            "1",
            "--layer-id",
            "3",
        ])
        .expect("parse vector rasterize-text");
        match rast_cli.cmd {
            SubCmd::Vector(sub @ VectorSubCmd::RasterizeText { .. }) => {
                let cmd = build_vector_text_command(sub).expect("build rasterize_text_layer");
                assert!(matches!(
                    cmd,
                    AppCommand::RasterizeTextLayer {
                        doc_id: Some(1),
                        layer_id: Some(3),
                    }
                ));
            }
            _ => panic!("expected VectorSubCmd::RasterizeText"),
        }

        let thumb_cli = Cli::try_parse_from([
            "photon-painter-ctl",
            "layer",
            "thumbnail",
            "--doc-id",
            "2",
            "--id",
            "5",
            "--size",
            "48",
        ])
        .expect("parse layer thumbnail");
        assert!(matches!(
            thumb_cli.cmd,
            SubCmd::Layer(LayerSubCmd::Thumbnail {
                doc_id: Some(2),
                id: 5,
                size: 48,
                out: None,
            })
        ));
    }
}
