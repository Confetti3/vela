//! MilkDrop visuals, drawn by libprojectM into a texture.
//!
//! The library is a file beside the program that is loaded when a visual is
//! first wanted, so Vela starts and runs the same without it. Presets come
//! from a folder of `.milk` files and from packs, which stay zipped.

use anyhow::{Context, Result, bail};
use eframe::glow::{self, HasContext};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const LIBRARY: &str = if cfg!(windows) {
    "projectM-4.dll"
} else if cfg!(target_os = "macos") {
    "libprojectM-4.dylib"
} else {
    "libprojectM-4.so"
};
/// Presets that come with Vela.
const OWN: [(&str, &str); 3] = [
    ("Vela/Harbour lights", include_str!("../assets/milkdrop/Harbour lights.milk")),
    ("Vela/Compass rose", include_str!("../assets/milkdrop/Compass rose.milk")),
    ("Vela/Deep water", include_str!("../assets/milkdrop/Deep water.milk")),
];
/// A preset is a few kilobytes of text.
const LARGEST: u64 = 2 << 20;

/// A library of presets that projectM's makers look after on GitHub.
#[derive(Debug, PartialEq, Eq)]
pub struct Pack {
    pub name: &'static str,
    pub detail: &'static str,
    address: &'static str,
}

pub const PACKS: [Pack; 2] = [
    Pack {
        name: "MilkDrop's own",
        detail: "The 550 presets MilkDrop 2 came with. 1 MB",
        address: "https://github.com/projectM-visualizer/presets-milkdrop-original/archive/refs/heads/master.zip",
    },
    Pack {
        name: "Cream of the Crop",
        detail: "9,700 picked by Jason Fletcher. 32 MB",
        address: "https://github.com/projectM-visualizer/presets-cream-of-the-crop/archive/refs/heads/master.zip",
    },
];

impl Pack {
    fn file(&self, folder: &Path) -> PathBuf {
        folder.join(format!("{}.zip", self.name))
    }

    pub fn is_here(&self, folder: &Path) -> bool {
        self.file(folder).is_file()
    }

    pub fn download(&self, folder: &Path, cancel: &AtomicBool, tell: &dyn Fn(u64)) -> Result<()> {
        let part = folder.join("pack.part");
        crate::fetch::file(self.address, &part, 200 << 20, cancel, tell)?;
        let checked = check_zip(&part).and_then(|()| Ok(std::fs::rename(&part, self.file(folder))?));
        if checked.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        checked
    }
}

fn check_zip(path: &Path) -> Result<()> {
    zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path)?)).context("that is not a whole .zip file")?;
    Ok(())
}

/// Copy a preset or a pack someone brought to where presets live.
pub fn add(folder: &Path, path: &Path) -> Result<()> {
    let name = path.file_name().context("that is not a file")?;
    let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match kind.as_str() {
        "milk" => {}
        "zip" => check_zip(path)?,
        _ => bail!("{} is neither a .milk file nor a .zip of them", name.to_string_lossy()),
    }
    std::fs::create_dir_all(folder)?;
    std::fs::copy(path, folder.join(name)).with_context(|| format!("could not copy {}", name.to_string_lossy()))?;
    Ok(())
}

/// Where it shows inside Vela while music plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    Off,
    /// In the scene at the top of a page, where the boat is otherwise.
    #[default]
    Scene,
    /// Behind the whole window.
    Whole,
}

impl Backdrop {
    pub const ALL: [Self; 3] = [Self::Scene, Self::Whole, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Scene => "Top of the page",
            Self::Whole => "Whole window",
        }
    }
}

/// What the listener chose, in `milkdrop.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub saved: BTreeSet<String>,
    /// Never shown again.
    pub blocked: BTreeSet<String>,
    pub only_saved: bool,
    /// Stay with the current preset.
    pub hold: bool,
    pub seconds: u32,
    pub current: String,
    pub backdrop: Backdrop,
    /// How much of it shows through the whole window.
    pub strength: f32,
    /// In a window of its own, and whether that stays above the others.
    pub window: bool,
    pub on_top: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            saved: BTreeSet::new(),
            blocked: BTreeSet::new(),
            only_saved: false,
            hold: false,
            seconds: 30,
            current: OWN[0].0.to_owned(),
            backdrop: Backdrop::default(),
            strength: 0.35,
            window: false,
            on_top: false,
        }
    }
}

impl Choices {
    pub fn load(path: &Path) -> Self {
        let read = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok());
        let mut choices = read.unwrap_or_default();
        choices.seconds = choices.seconds.clamp(5, 600);
        choices.strength = if choices.strength.is_finite() { choices.strength.clamp(0.05, 0.9) } else { 0.35 };
        choices
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        crate::store::write_atomic(path, &serde_json::to_vec_pretty(self)?)
    }

    /// Presets that may come up by themselves.
    pub fn pool<'a>(&self, all: &'a [Preset]) -> Vec<&'a Preset> {
        let open = |preset: &&Preset| !self.blocked.contains(&preset.name) && !preset.name.contains("/! ");
        let saved: Vec<&Preset> = all.iter().filter(open).filter(|preset| self.saved.contains(&preset.name)).collect();
        if self.only_saved && !saved.is_empty() { saved } else { all.iter().filter(open).collect() }
    }

    /// Another one than the current, by a random number.
    pub fn another<'a>(&self, all: &'a [Preset], random: u64) -> Option<&'a Preset> {
        let mut pool = self.pool(all);
        if pool.len() > 1 {
            pool.retain(|preset| preset.name != self.current);
        }
        (!pool.is_empty()).then(|| pool[(random % pool.len() as u64) as usize])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Own(usize),
    File(PathBuf),
    /// An entry of a pack.
    Zip(Arc<PathBuf>, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    /// Its folders and title, joined by slashes. Also its identity.
    pub name: String,
    place: Place,
}

impl Preset {
    pub fn title(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }

    pub fn folder(&self) -> &str {
        self.name.rsplit_once('/').map_or("", |(folder, _)| folder)
    }

    pub fn read(&self) -> Result<String> {
        let mut bytes = Vec::new();
        match &self.place {
            Place::Own(at) => return Ok(OWN[*at].1.to_owned()),
            Place::File(path) => std::fs::File::open(path)?.take(LARGEST).read_to_end(&mut bytes)?,
            Place::Zip(pack, at) => {
                let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(pack.as_path())?))?;
                zip.by_index(*at)?.take(LARGEST).read_to_end(&mut bytes)?
            }
        };
        // Old presets are in the code page of whoever wrote them; the parts
        // that matter are plain ASCII.
        Ok(String::from_utf8_lossy(&bytes).replace('\0', ""))
    }
}

/// Every preset there is: Vela's own, loose files, and packs.
pub fn presets(folder: &Path) -> Vec<Preset> {
    let mut all: Vec<Preset> =
        OWN.iter().enumerate().map(|(at, (name, _))| Preset { name: (*name).to_owned(), place: Place::Own(at) }).collect();
    let is = |path: &Path, kind: &str| path.extension().is_some_and(|end| end.eq_ignore_ascii_case(kind));
    let mut rest = Vec::new();
    for entry in walkdir::WalkDir::new(folder).max_depth(6).into_iter().flatten().filter(|entry| entry.file_type().is_file()) {
        let path = entry.path();
        if is(path, "milk") {
            let inside = path.strip_prefix(folder).unwrap_or(path).with_extension("");
            let name = inside.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            rest.push(Preset { name, place: Place::File(path.to_owned()) });
        } else if is(path, "zip")
            && let Ok(file) = std::fs::File::open(path)
            && let Ok(zip) = zip::ZipArchive::new(std::io::BufReader::new(file))
        {
            let (pack, holder) = (Arc::new(path.to_owned()), path.file_stem().unwrap_or_default().to_string_lossy());
            for (at, inside) in zip.file_names().enumerate() {
                let Ok(inside) = inside else { continue };
                if !inside.to_ascii_lowercase().ends_with(".milk") {
                    continue;
                }
                // Packs from GitHub wrap everything in one more folder.
                let inside = &inside[..inside.len() - 5];
                let inside = inside.split_once('/').map_or(inside, |(top, rest)| if top.ends_with("-master") { rest } else { inside });
                // Entries are looked up by number, which follows this order.
                rest.push(Preset { name: format!("{holder}/{inside}"), place: Place::Zip(pack.clone(), at) });
            }
        }
    }
    rest.sort_by_cached_key(|preset| preset.name.to_lowercase());
    all.extend(rest);
    all
}

type Handle = *mut c_void;
type Failed = unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void);

/// The few functions of the library that Vela uses.
struct Calls {
    destroy: unsafe extern "C" fn(Handle),
    load: unsafe extern "C" fn(Handle, *const c_char, bool),
    pcm: unsafe extern "C" fn(Handle, *const f32, u32, i32),
    render: unsafe extern "C" fn(Handle),
    resize: unsafe extern "C" fn(Handle, usize, usize),
    // Last, so the functions go before the library they are in.
    _library: libloading::Library,
}

pub struct Engine {
    calls: Calls,
    handle: Handle,
    gl: Arc<glow::Context>,
    target: glow::Framebuffer,
    texture: glow::Texture,
    pub id: egui::TextureId,
    pub size: [u32; 2],
    broken: Box<Mutex<Option<String>>>,
}

fn library() -> Result<libloading::Library> {
    let exe = std::env::current_exe()?;
    // One that cargo just built has it in the project instead.
    let project = exe.ancestors().find(|folder| folder.ends_with("target")).and_then(Path::parent);
    let project = project.map(|folder| folder.join("vendor").join(LIBRARY));
    for path in [exe.with_file_name(LIBRARY)].into_iter().chain(project) {
        // Full paths only: never whatever the system finds by that name.
        if path.is_file() {
            // SAFETY: libprojectM does nothing on loading beyond setting
            // itself up.
            return unsafe { libloading::Library::new(&path) }.with_context(|| format!("could not load {}", path.display()));
        }
    }
    bail!("MilkDrop needs {LIBRARY} beside Vela")
}

unsafe extern "C" fn failed(_: *const c_char, why: *const c_char, data: *mut c_void) {
    if data.is_null() || why.is_null() {
        return;
    }
    // SAFETY: `data` is the engine's own box, which outlives the instance
    // that calls this; `why` is a string for the length of the call.
    let (slot, why) = unsafe { (&*data.cast::<Mutex<Option<String>>>(), CStr::from_ptr(why)) };
    if let Ok(mut slot) = slot.lock() {
        *slot = Some(why.to_string_lossy().into_owned());
    }
}

impl Engine {
    pub fn new(frame: &mut eframe::Frame) -> Result<Self> {
        let gl = frame.gl().context("MilkDrop needs OpenGL")?.clone();
        let library = library()?;
        // SAFETY: names and types are those of projectM's C interface, whose
        // major version is part of the file name.
        let (calls, create, on_failure, soft, hard, lock, aspect) = unsafe {
            macro_rules! call {
                ($name:literal) => {
                    *library.get(concat!($name, "\0").as_bytes())?
                };
            }
            let create: unsafe extern "C" fn() -> Handle = call!("projectm_create");
            let on_failure: unsafe extern "C" fn(Handle, Failed, *mut c_void) =
                call!("projectm_set_preset_switch_failed_event_callback");
            let soft: unsafe extern "C" fn(Handle, f64) = call!("projectm_set_soft_cut_duration");
            let hard: unsafe extern "C" fn(Handle, bool) = call!("projectm_set_hard_cut_enabled");
            let lock: unsafe extern "C" fn(Handle, bool) = call!("projectm_set_preset_locked");
            let aspect: unsafe extern "C" fn(Handle, bool) = call!("projectm_set_aspect_correction");
            let calls = Calls {
                destroy: call!("projectm_destroy"),
                load: call!("projectm_load_preset_data"),
                pcm: call!("projectm_pcm_add_float"),
                render: call!("projectm_opengl_render_frame"),
                resize: call!("projectm_set_window_size"),
                _library: library,
            };
            (calls, create, on_failure, soft, hard, lock, aspect)
        };
        let broken: Box<Mutex<Option<String>>> = Box::default();
        // SAFETY: this runs on the window's thread with its context current,
        // and every handle comes from the call before.
        unsafe {
            let target = gl.create_framebuffer().map_err(anyhow::Error::msg)?;
            let texture = gl.create_texture().map_err(anyhow::Error::msg)?;
            let handle = create();
            tidy(&gl);
            if handle.is_null() {
                gl.delete_framebuffer(target);
                gl.delete_texture(texture);
                bail!("this graphics card cannot draw MilkDrop");
            }
            on_failure(handle, failed, std::ptr::from_ref::<Mutex<Option<String>>>(&broken).cast_mut().cast());
            // Vela decides when to change, so it can leave presets out.
            lock(handle, true);
            hard(handle, false);
            soft(handle, 2.5);
            aspect(handle, true);
            let id = frame.register_native_glow_texture(texture);
            Ok(Self { calls, handle, gl, target, texture, id, size: [0, 0], broken })
        }
    }

    /// Change to a preset, given its text.
    pub fn load(&mut self, text: String, smooth: bool) -> Result<()> {
        let text = CString::new(text).context("not a preset")?;
        // SAFETY: the context is current (see `new`), and the text lives on.
        unsafe {
            (self.calls.load)(self.handle, text.as_ptr(), smooth && self.size[0] > 0);
            tidy(&self.gl);
        }
        match self.broken.lock().ok().and_then(|mut slot| slot.take()) {
            Some(problem) => bail!("{problem}"),
            None => Ok(()),
        }
    }

    /// Draw one frame to the sound since the last one.
    pub fn draw(&mut self, size: [u32; 2], samples: &[f32]) {
        let gl = &self.gl;
        // SAFETY: the context is current, and the framebuffer and texture
        // are this engine's own. `tidy` hands the state back to egui.
        unsafe {
            let before = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.target));
            if self.size != size {
                self.size = size;
                let [width, height] = size.map(|side| side as i32);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                // Without alpha, which presets leave in any state.
                gl.tex_image_2d(
                    glow::TEXTURE_2D, 0, glow::RGB8 as i32, width, height, 0,
                    glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None),
                );
                for (name, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
                }
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.texture), 0,
                );
                (self.calls.resize)(self.handle, size[0] as usize, size[1] as usize);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.target));
            }
            if !samples.is_empty() {
                (self.calls.pcm)(self.handle, samples.as_ptr(), samples.len() as u32, 1);
            }
            (self.calls.render)(self.handle);
            tidy(gl);
            gl.bind_framebuffer(glow::FRAMEBUFFER, before);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: engines are dropped on the window's thread, while its
        // context is current. eframe never draws an old texture's ID again.
        unsafe {
            (self.calls.destroy)(self.handle);
            tidy(&self.gl);
            self.gl.delete_framebuffer(self.target);
            self.gl.delete_texture(self.texture);
        }
    }
}

/// Put back what egui takes for granted.
unsafe fn tidy(gl: &glow::Context) {
    // SAFETY: plain state changes on the current context.
    unsafe {
        for flag in [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::STENCIL_TEST, glow::SCISSOR_TEST] {
            gl.disable(flag);
        }
        gl.use_program(None);
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        gl.color_mask(true, true, true, true);
        for unit in (0..16).rev() {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_sampler(unit, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn named(name: &str) -> Preset {
        Preset { name: name.into(), place: Place::Own(0) }
    }

    #[test]
    fn blocked_presets_never_come_up_and_saved_ones_can_be_all_there_is() {
        let all: Vec<Preset> = ["a", "b", "c", "pack/! Transition/x"].map(named).into();
        let mut choices = Choices { current: "a".into(), ..Choices::default() };
        choices.blocked.insert("b".into());
        for random in 0..20 {
            assert_eq!(choices.another(&all, random).unwrap().name, "c");
        }
        choices.only_saved = true;
        // Nothing saved yet: everything that is not blocked.
        assert_eq!(choices.pool(&all).len(), 2);
        choices.saved.extend(["a".into(), "b".into()]);
        assert_eq!(choices.another(&all, 7).unwrap().name, "a");
        choices.blocked.extend(["a".into(), "c".into()]);
        assert!(choices.another(&all, 1).is_none());
    }

    #[test]
    fn presets_are_found_loose_and_in_packs() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("mine")).unwrap();
        std::fs::write(folder.path().join("mine/One.milk"), "[preset00]\nzoom=1").unwrap();
        std::fs::write(folder.path().join("notes.txt"), "no").unwrap();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(folder.path().join("Pack.zip")).unwrap());
        for (name, text) in [("p-master/readme.md", "x"), ("p-master/Dancer/Two.milk", "two"), ("p-master/Three.MILK", "three")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let all = presets(folder.path());
        let names: Vec<&str> = all[OWN.len()..].iter().map(|preset| preset.name.as_str()).collect();
        assert_eq!(names, ["mine/One", "Pack/Dancer/Two", "Pack/Three"]);
        let two = &all[OWN.len() + 1];
        assert_eq!((two.title(), two.folder(), two.read().unwrap().as_str()), ("Two", "Pack/Dancer", "two"));
        assert_eq!(all[OWN.len() + 2].read().unwrap(), "three");
        assert!(all[0].read().unwrap().contains("[preset00]"));
    }

    #[test]
    fn dropped_files_are_kept_if_they_are_presets() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("milkdrop"));
        std::fs::create_dir(&from).unwrap();
        for name in ["One.milk", "Broken.zip", "song.mp3"] {
            std::fs::write(from.join(name), "x").unwrap();
        }
        add(&to, &from.join("One.milk")).unwrap();
        assert!(add(&to, &from.join("Broken.zip")).is_err());
        assert!(add(&to, &from.join("song.mp3")).unwrap_err().to_string().contains("neither"));
        assert!(presets(&to).iter().any(|preset| preset.name == "One"));
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
    }

    /// `cargo test --lib packs_live -- --ignored --nocapture`
    #[test]
    #[ignore = "downloads from GitHub"]
    fn packs_live() {
        let folder = tempfile::tempdir().unwrap();
        for pack in &PACKS {
            pack.download(folder.path(), &AtomicBool::new(false), &|_| {}).unwrap();
            assert!(pack.is_here(folder.path()));
            let all = presets(folder.path());
            let mine: Vec<_> = all.iter().filter(|preset| preset.name.starts_with(pack.name)).collect();
            let size = std::fs::metadata(pack.file(folder.path())).unwrap().len();
            println!("{}: {} presets, {} KB, such as {}", pack.name, mine.len(), size / 1000, mine[0].name);
            assert!(!mine[0].read().unwrap().is_empty());
        }
    }

    #[test]
    fn choices_survive_a_restart_and_a_bad_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("milkdrop.json");
        let choices = Choices { backdrop: Backdrop::Whole, saved: ["a".to_owned()].into(), ..Choices::default() };
        choices.save(&path).unwrap();
        assert_eq!(Choices::load(&path), choices);
        std::fs::write(&path, r#"{"strength": 90, "seconds": 0}"#).unwrap();
        let choices = Choices::load(&path);
        assert_eq!((choices.strength, choices.seconds), (0.9, 5));
        std::fs::write(&path, "nonsense").unwrap();
        assert_eq!(Choices::load(&path), Choices::default());
    }
}
