//! A small safe wrapper around the parts of SteamVR (OpenVR) that the panel uses.
//!
//! DoreenOS joins SteamVR as an overlay program: SteamVR draws and tracks, and nothing is loaded
//! into the game. Only head, hand and finger positions are read; no controller button is bound, and
//! the panel never asks SteamVR for its laser pointer.

use crate::align::Directions;
use crate::bindings as vr;
use crate::space::{Pose, Vec3};
use anyhow::{Context, bail};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The folder next to the program with Valve's library and the input files. The installer puts it
/// there, and so does a build (`resources` in `tauri.conf.json`).
const FILES: &str = "vr";

/// How many devices SteamVR can track, and its "no such device" (constants of openvr_capi.h).
const MAX_DEVICES: usize = 64;
const NO_DEVICE: vr::TrackedDeviceIndex_t = u32::MAX;

/// How many bones a SteamVR hand has, and the ones we use.
const BONES: usize = 31;
const WRIST: usize = 1;
const THUMB_TIP: usize = 5;
const INDEX_KNUCKLE: usize = 7;
const LITTLE_KNUCKLE: usize = 22;
const INDEX_TIP: usize = 10;

/// Every position is in the room, with the floor at height 0.
const ROOM: vr::ETrackingUniverseOrigin = vr::ETrackingUniverseOrigin_TrackingUniverseStanding;

/// A hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Left, Side::Right];

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "LEFT",
            Side::Right => "RIGHT",
        }
    }
}

/// One flat picture floating in the room.
#[derive(Debug, Clone, Copy)]
pub struct Overlay(vr::VROverlayHandle_t);

/// A hand in sight: where it is and, in its own space, two fingertips and its directions.
pub struct Pointer {
    pub pose: Pose,
    /// The index fingertip.
    pub tip: Vec3,
    pub thumb: Vec3,
    pub directions: Directions,
}

/// SteamVR's frame counters for the game that runs now, since it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameCounts {
    /// Windows' number for the game's process.
    pub game: u32,
    /// Everything the headset was given, repeated frames too.
    pub shown: u32,
    /// An old frame stayed on, not even turned with the head.
    pub dropped: u32,
    /// An old frame was shown again, turned with the head.
    pub repeated: u32,
    /// New frames the game handed in.
    pub from_game: u32,
}

/// The start of SteamVR's compositor table, up to the one function used here. From openvr_capi.h.
#[repr(C)]
struct CompositorTable {
    others: [Option<unsafe extern "C" fn()>; 13],
    get_cumulative_stats: Option<unsafe extern "C" fn(*mut CumulativeStats, u32)>,
}

/// Compositor_CumulativeStats: 16 counters, then 3 sums of times.
#[repr(C)]
#[derive(Default)]
struct CumulativeStats {
    counters: [u32; 16],
    times: [f64; 3],
}

/// The connection to SteamVR. Dropping it leaves SteamVR.
pub struct OpenVr {
    system: &'static vr::VR_IVRSystem_FnTable,
    input: &'static vr::VR_IVRInput_FnTable,
    overlay: &'static vr::VR_IVROverlay_FnTable,
    /// Only for counting frames, so the panel also works without it.
    compositor: Option<&'static CompositorTable>,
    action_set: vr::VRActionSetHandle_t,
    /// The finger actions, in the order of [`Side::BOTH`].
    fingers: [vr::VRActionHandle_t; 2],
}

/// Calls a function of a SteamVR function table. Every table comes from SteamVR complete.
macro_rules! call {
    ($table:expr, $name:ident ( $($arg:expr),* )) => {
        ($table.$name.expect(concat!("SteamVR has no ", stringify!($name))))($($arg),*)
    };
}

/// Where our own files are.
fn files() -> anyhow::Result<PathBuf> {
    let program = std::env::current_exe()?;
    let folder = program.parent().context("the program has no folder")?;
    Ok(folder.join(FILES))
}

/// Valve's library, loaded once and kept until the program ends.
fn library() -> anyhow::Result<&'static Library> {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let path = files()?.join("openvr_api.dll");
    // SAFETY: this is Valve's own library; loading it runs no code of ours.
    let library = unsafe { Library::new(&path) }
        .with_context(|| format!("could not load {}", path.display()))?;
    Ok(LIBRARY.get_or_init(|| library))
}

/// Enters SteamVR as this kind of program. The inner error is SteamVR's reason to refuse.
fn enter(kind: vr::EVRApplicationType) -> anyhow::Result<Result<(), String>> {
    let library = library()?;
    // SAFETY: the signature is that of openvr_capi.h.
    unsafe {
        let init: libloading::Symbol<
            unsafe extern "C" fn(*mut c_int, c_int, *const c_char) -> u32,
        > = library.get(b"VR_InitInternal2\0")?;
        let mut error: c_int = 0;
        init(&mut error, kind, std::ptr::null());
        Ok(match error {
            0 => Ok(()),
            _ => Err(init_error(library, error)),
        })
    }
}

/// Leaves SteamVR.
fn leave() {
    // SAFETY: the signature is that of openvr_capi.h; leaving is allowed at any time.
    unsafe {
        if let Ok(library) = library()
            && let Ok(leave) = library.get::<unsafe extern "C" fn()>(b"VR_ShutdownInternal\0")
        {
            leave();
        }
    }
}

/// Whether SteamVR runs, and if not, its own words for it. A background program never starts
/// SteamVR; an overlay program would.
pub fn is_running() -> anyhow::Result<Result<(), String>> {
    let answer = enter(vr::EVRApplicationType_VRApplication_Background)?;
    if answer.is_ok() {
        leave();
    }
    Ok(answer)
}

impl OpenVr {
    /// Joins SteamVR and turns on the finger actions. Look with [`is_running`] first.
    pub fn join() -> anyhow::Result<OpenVr> {
        if let Err(why) = enter(vr::EVRApplicationType_VRApplication_Overlay)? {
            bail!("SteamVR didn't let DoreenOS in: {why}");
        }
        // SAFETY: SteamVR said yes just now.
        let joined = unsafe { Self::set_up(library()?) };
        if joined.is_err() {
            leave();
        }
        joined
    }

    /// The part of [`OpenVr::join`] after SteamVR said yes.
    ///
    /// # Safety
    /// `library` must be Valve's library, with SteamVR joined.
    unsafe fn set_up(library: &'static Library) -> anyhow::Result<OpenVr> {
        // SAFETY: each name asks for exactly the table version the bindings were made from.
        let (system, input, overlay) = unsafe {
            (
                table::<vr::VR_IVRSystem_FnTable>(library, c"FnTable:IVRSystem_026")?,
                table::<vr::VR_IVRInput_FnTable>(library, c"FnTable:IVRInput_011")?,
                table::<vr::VR_IVROverlay_FnTable>(library, c"FnTable:IVROverlay_028")?,
            )
        };
        // SAFETY: as above; `CompositorTable` is the start of this version's table.
        let compositor =
            unsafe { table::<CompositorTable>(library, c"FnTable:IVRCompositor_029") }.ok();
        let mut joined = OpenVr {
            system,
            input,
            overlay,
            compositor,
            action_set: 0,
            fingers: [0; 2],
        };
        let manifest = files()?.join("input").join("actions.json");
        let manifest = CString::new(manifest.to_string_lossy().as_bytes())?;
        // SAFETY: the strings live through each call, and SteamVR only reads them.
        unsafe {
            input_ok(
                "reading the input file",
                call!(input, SetActionManifestPath(manifest.as_ptr().cast_mut())),
            )?;
            input_ok(
                "finding the action set",
                call!(
                    input,
                    GetActionSetHandle(
                        c"/actions/panel".as_ptr().cast_mut(),
                        &mut joined.action_set
                    )
                ),
            )?;
            let names = [
                c"/actions/panel/in/left_hand",
                c"/actions/panel/in/right_hand",
            ];
            for (name, handle) in names.into_iter().zip(&mut joined.fingers) {
                input_ok(
                    "finding a hand action",
                    call!(input, GetActionHandle(name.as_ptr().cast_mut(), handle)),
                )?;
            }
        }
        Ok(joined)
    }

    /// Whether SteamVR is closing and wants every program to leave.
    pub fn is_closing(&self) -> bool {
        let mut event = vr::VREvent_t::default();
        // SAFETY: `event` is a valid place for one event, and its size is passed along.
        unsafe {
            while call!(
                self.system,
                PollNextEvent(&mut event, size_of::<vr::VREvent_t>() as u32)
            ) {
                if event.eventType == vr::EVREventType_VREvent_Quit as u32 {
                    call!(self.system, AcknowledgeQuit_Exiting());
                    return true;
                }
            }
        }
        false
    }

    /// Takes in the newest finger data. Call once before reading the hands.
    pub fn update(&self) -> anyhow::Result<()> {
        // Normal priority: the game keeps every input it has bound.
        let mut set = vr::VRActiveActionSet_t {
            ulActionSet: self.action_set,
            ..Default::default()
        };
        // SAFETY: one valid set, with its size and count.
        let error = unsafe {
            call!(
                self.input,
                UpdateActionState(&mut set, size_of::<vr::VRActiveActionSet_t>() as u32, 1)
            )
        };
        input_ok("reading the hands", error)
    }

    /// The device SteamVR uses as this hand, if there is one.
    fn device(&self, side: Side) -> Option<vr::TrackedDeviceIndex_t> {
        let role = match side {
            Side::Left => vr::ETrackedControllerRole_TrackedControllerRole_LeftHand,
            Side::Right => vr::ETrackedControllerRole_TrackedControllerRole_RightHand,
        };
        // SAFETY: plain values in and out.
        let device = unsafe { call!(self.system, GetTrackedDeviceIndexForControllerRole(role)) };
        (device != NO_DEVICE).then_some(device)
    }

    /// Where a device is now, or `None` while SteamVR doesn't know.
    fn pose(&self, device: vr::TrackedDeviceIndex_t) -> Option<Pose> {
        let mut poses = [vr::TrackedDevicePose_t::default(); MAX_DEVICES];
        // SAFETY: the array holds as many poses as we say it does.
        unsafe {
            call!(
                self.system,
                GetDeviceToAbsoluteTrackingPose(ROOM, 0.0, poses.as_mut_ptr(), MAX_DEVICES as u32)
            );
        }
        let pose = poses
            .get(device as usize)
            .filter(|pose| pose.bPoseIsValid)?;
        Some(Pose::from_rows(pose.mDeviceToAbsoluteTracking.m))
    }

    /// Where the headset is. It is always device 0.
    pub fn head(&self) -> Option<Pose> {
        self.pose(0)
    }

    /// A hand and its index finger. `None` while the hand is out of sight.
    pub fn pointer(&self, side: Side) -> Option<Pointer> {
        let hand = self.pose(self.device(side)?)?;
        let action = self.fingers[side as usize];
        let mut data = vr::InputSkeletalActionData_t::default();
        let mut bones = [vr::VRBoneTransform_t::default(); BONES];
        // SAFETY: both pointers are to valid values, passed with their size or length.
        let error = unsafe {
            let size = size_of::<vr::InputSkeletalActionData_t>() as u32;
            let error = call!(self.input, GetSkeletalActionData(action, &mut data, size));
            if error != 0 || !data.bActive {
                return None;
            }
            call!(
                self.input,
                GetSkeletalBoneData(
                    action,
                    vr::EVRSkeletalTransformSpace_VRSkeletalTransformSpace_Model,
                    vr::EVRSkeletalMotionRange_VRSkeletalMotionRange_WithoutController,
                    bones.as_mut_ptr(),
                    BONES as u32
                )
            )
        };
        if error != 0 {
            return None;
        }
        let bone = |i: usize| {
            let [x, y, z, _] = bones[i].position.v;
            Vec3::new(x, y, z)
        };
        Some(Pointer {
            pose: hand,
            tip: bone(INDEX_TIP),
            thumb: bone(THUMB_TIP),
            directions: Directions::new(
                matches!(side, Side::Right),
                bone(WRIST),
                bone(INDEX_KNUCKLE),
                bone(LITTLE_KNUCKLE),
            )?,
        })
    }

    /// Makes an overlay `width` metres wide. It stays hidden until [`OpenVr::show`].
    /// `order` decides which one is in front when two overlap.
    pub fn new_overlay(
        &self,
        key: &CStr,
        name: &CStr,
        width: f32,
        order: u32,
    ) -> anyhow::Result<Overlay> {
        let mut handle = 0;
        // SAFETY: the strings live through the call, and SteamVR only reads them.
        unsafe {
            let (key, name) = (key.as_ptr().cast_mut(), name.as_ptr().cast_mut());
            overlay_ok(call!(self.overlay, CreateOverlay(key, name, &mut handle)))?;
            overlay_ok(call!(self.overlay, SetOverlaySortOrder(handle, order)))?;
        }
        let overlay = Overlay(handle);
        self.resize(overlay, width)?;
        Ok(overlay)
    }

    /// Sets how wide an overlay is in the room, in metres.
    pub fn resize(&self, overlay: Overlay, width: f32) -> anyhow::Result<()> {
        // SAFETY: plain values in and out.
        overlay_ok(unsafe { call!(self.overlay, SetOverlayWidthInMeters(overlay.0, width)) })
    }

    /// The number of the graphics card SteamVR uses, if it knows.
    pub fn graphics_card(&self) -> Option<u32> {
        let mut number = -1;
        // SAFETY: SteamVR writes the number during the call.
        unsafe { call!(self.system, GetDXGIOutputInfo(&mut number)) };
        number.try_into().ok()
    }

    /// The frame counters, or `None` while no VR game ran yet.
    pub fn frame_counts(&self) -> Option<FrameCounts> {
        let count = self.compositor?.get_cumulative_stats?;
        let mut stats = CumulativeStats::default();
        // SAFETY: SteamVR writes at most the size we pass.
        unsafe { count(&mut stats, size_of::<CumulativeStats>() as u32) };
        let [game, shown, dropped, repeated, ..] = stats.counters;
        (game != 0).then_some(FrameCounts {
            game,
            shown,
            dropped,
            repeated,
            from_game: stats.counters[15],
        })
    }

    /// Shows a picture from [`crate::picture`] on an overlay.
    pub fn paint(&self, overlay: Overlay, picture: *mut c_void) -> anyhow::Result<()> {
        let mut texture = vr::Texture_t {
            handle: picture,
            eType: vr::ETextureType_TextureType_DirectX,
            eColorSpace: vr::EColorSpace_ColorSpace_Auto,
        };
        // SAFETY: the description lives through the call; the picture is kept by its owner.
        overlay_ok(unsafe { call!(self.overlay, SetOverlayTexture(overlay.0, &mut texture)) })
    }

    pub fn place(&self, overlay: Overlay, pose: &Pose) -> anyhow::Result<()> {
        let mut matrix = vr::HmdMatrix34_t { m: pose.to_rows() };
        // SAFETY: the matrix lives through the call.
        overlay_ok(unsafe {
            call!(
                self.overlay,
                SetOverlayTransformAbsolute(overlay.0, ROOM, &mut matrix)
            )
        })
    }

    pub fn show(&self, overlay: Overlay, visible: bool) -> anyhow::Result<()> {
        // SAFETY: plain values in and out.
        overlay_ok(unsafe {
            if visible {
                call!(self.overlay, ShowOverlay(overlay.0))
            } else {
                call!(self.overlay, HideOverlay(overlay.0))
            }
        })
    }
}

impl Drop for OpenVr {
    fn drop(&mut self) {
        leave();
    }
}

/// One of SteamVR's function tables.
///
/// # Safety
/// `T` must be the table that `version` names.
unsafe fn table<T>(library: &Library, version: &CStr) -> anyhow::Result<&'static T> {
    let mut error: c_int = 0;
    // SAFETY: the signature is that of openvr_capi.h. SteamVR keeps a table until we leave.
    unsafe {
        let get: libloading::Symbol<unsafe extern "C" fn(*const c_char, *mut c_int) -> isize> =
            library.get(b"VR_GetGenericInterface\0")?;
        let table = get(version.as_ptr(), &mut error) as *const T;
        if error != 0 || table.is_null() {
            bail!("this SteamVR has no {version:?}: update SteamVR");
        }
        Ok(&*table)
    }
}

/// SteamVR's own words for why it refused.
///
/// # Safety
/// `library` must be Valve's library.
unsafe fn init_error(library: &Library, error: c_int) -> String {
    // SAFETY: the signature is that of openvr_capi.h, and the text is a constant in the library.
    unsafe {
        let Ok(text) = library.get::<unsafe extern "C" fn(c_int) -> *const c_char>(
            b"VR_GetVRInitErrorAsEnglishDescription\0",
        ) else {
            return format!("error {error}");
        };
        CStr::from_ptr(text(error)).to_string_lossy().into_owned()
    }
}

/// Turns an input error number into an error that says what we were doing.
fn input_ok(doing: &str, error: vr::EVRInputError) -> anyhow::Result<()> {
    if error != 0 {
        bail!("SteamVR input error {error} while {doing}");
    }
    Ok(())
}

/// Turns an overlay error number into an error.
fn overlay_ok(error: vr::EVROverlayError) -> anyhow::Result<()> {
    if error != 0 {
        bail!("SteamVR overlay error {error}");
    }
    Ok(())
}
