/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_FAST_FORWARD`])
pub const SDLK_MEDIA_FAST_FORWARD: SDL_Keycode = SDL_Keycode::MEDIA_FAST_FORWARD;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_REWIND`])
pub const SDLK_MEDIA_REWIND: SDL_Keycode = SDL_Keycode::MEDIA_REWIND;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_NEXT_TRACK`])
pub const SDLK_MEDIA_NEXT_TRACK: SDL_Keycode = SDL_Keycode::MEDIA_NEXT_TRACK;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_PREVIOUS_TRACK`])
pub const SDLK_MEDIA_PREVIOUS_TRACK: SDL_Keycode = SDL_Keycode::MEDIA_PREVIOUS_TRACK;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_STOP`])
pub const SDLK_MEDIA_STOP: SDL_Keycode = SDL_Keycode::MEDIA_STOP;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_EJECT`])
pub const SDLK_MEDIA_EJECT: SDL_Keycode = SDL_Keycode::MEDIA_EJECT;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_PLAY_PAUSE`])
pub const SDLK_MEDIA_PLAY_PAUSE: SDL_Keycode = SDL_Keycode::MEDIA_PLAY_PAUSE;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_MEDIA_SELECT`])
pub const SDLK_MEDIA_SELECT: SDL_Keycode = SDL_Keycode::MEDIA_SELECT;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_NEW`])
pub const SDLK_AC_NEW: SDL_Keycode = SDL_Keycode::AC_NEW;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_OPEN`])
pub const SDLK_AC_OPEN: SDL_Keycode = SDL_Keycode::AC_OPEN;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_CLOSE`])
pub const SDLK_AC_CLOSE: SDL_Keycode = SDL_Keycode::AC_CLOSE;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_EXIT`])
pub const SDLK_AC_EXIT: SDL_Keycode = SDL_Keycode::AC_EXIT;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_SAVE`])
pub const SDLK_AC_SAVE: SDL_Keycode = SDL_Keycode::AC_SAVE;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_PRINT`])
pub const SDLK_AC_PRINT: SDL_Keycode = SDL_Keycode::AC_PRINT;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_PROPERTIES`])
pub const SDLK_AC_PROPERTIES: SDL_Keycode = SDL_Keycode::AC_PROPERTIES;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_SEARCH`])
pub const SDLK_AC_SEARCH: SDL_Keycode = SDL_Keycode::AC_SEARCH;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_HOME`])
pub const SDLK_AC_HOME: SDL_Keycode = SDL_Keycode::AC_HOME;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_BACK`])
pub const SDLK_AC_BACK: SDL_Keycode = SDL_Keycode::AC_BACK;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_FORWARD`])
pub const SDLK_AC_FORWARD: SDL_Keycode = SDL_Keycode::AC_FORWARD;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_STOP`])
pub const SDLK_AC_STOP: SDL_Keycode = SDL_Keycode::AC_STOP;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_REFRESH`])
pub const SDLK_AC_REFRESH: SDL_Keycode = SDL_Keycode::AC_REFRESH;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_AC_BOOKMARKS`])
pub const SDLK_AC_BOOKMARKS: SDL_Keycode = SDL_Keycode::AC_BOOKMARKS;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_SOFTLEFT`])
pub const SDLK_SOFTLEFT: SDL_Keycode = SDL_Keycode::SOFTLEFT;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_SOFTRIGHT`])
pub const SDLK_SOFTRIGHT: SDL_Keycode = SDL_Keycode::SOFTRIGHT;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_CALL`])
pub const SDLK_CALL: SDL_Keycode = SDL_Keycode::CALL;
/// SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_ENDCALL`])
pub const SDLK_ENDCALL: SDL_Keycode = SDL_Keycode::ENDCALL;
/// Extended key Left Tab
pub const SDLK_LEFT_TAB: SDL_Keycode = SDL_Keycode::LEFT_TAB;
/// Extended key Level 5 Shift
pub const SDLK_LEVEL5_SHIFT: SDL_Keycode = SDL_Keycode::LEVEL5_SHIFT;
/// Extended key Multi-key Compose
pub const SDLK_MULTI_KEY_COMPOSE: SDL_Keycode = SDL_Keycode::MULTI_KEY_COMPOSE;
/// Extended key Left Meta
pub const SDLK_LMETA: SDL_Keycode = SDL_Keycode::LMETA;
/// Extended key Right Meta
pub const SDLK_RMETA: SDL_Keycode = SDL_Keycode::RMETA;
/// Extended key Left Hyper
pub const SDLK_LHYPER: SDL_Keycode = SDL_Keycode::LHYPER;
/// Extended key Right Hyper
pub const SDLK_RHYPER: SDL_Keycode = SDL_Keycode::RHYPER;

impl SDL_Keycode {
    /// Initialize a `SDL_Keycode` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint32) -> Self {
        Self(value)
    }
}

impl SDL_Keycode {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_Keycode {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::keycode::METADATA_SDL_Keycode;
}

#[inline(always)]
pub const fn SDL_SCANCODE_TO_KEYCODE(X: SDL_Scancode) -> Uint32 {
    ((X.0 as Uint32) | SDLK_SCANCODE_MASK.0)
}

/// Valid key modifiers (possibly OR'd together).
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_Keymod::NONE) | [`SDL_KMOD_NONE`] | no modifier is applicable. |
/// | [`LSHIFT`](SDL_Keymod::LSHIFT) | [`SDL_KMOD_LSHIFT`] | the left Shift key is down. |
/// | [`RSHIFT`](SDL_Keymod::RSHIFT) | [`SDL_KMOD_RSHIFT`] | the right Shift key is down. |
/// | [`LEVEL5`](SDL_Keymod::LEVEL5) | [`SDL_KMOD_LEVEL5`] | the Level 5 Shift key is down. |
/// | [`LCTRL`](SDL_Keymod::LCTRL) | [`SDL_KMOD_LCTRL`] | the left Ctrl (Control) key is down. |
/// | [`RCTRL`](SDL_Keymod::RCTRL) | [`SDL_KMOD_RCTRL`] | the right Ctrl (Control) key is down. |
/// | [`LALT`](SDL_Keymod::LALT) | [`SDL_KMOD_LALT`] | the left Alt key is down. |
/// | [`RALT`](SDL_Keymod::RALT) | [`SDL_KMOD_RALT`] | the right Alt key is down. |
/// | [`LGUI`](SDL_Keymod::LGUI) | [`SDL_KMOD_LGUI`] | the left GUI key (often the Windows key) is down. |
/// | [`RGUI`](SDL_Keymod::RGUI) | [`SDL_KMOD_RGUI`] | the right GUI key (often the Windows key) is down. |
/// | [`NUM`](SDL_Keymod::NUM) | [`SDL_KMOD_NUM`] | the Num Lock key (may be located on an extended keypad) is down. |
/// | [`CAPS`](SDL_Keymod::CAPS) | [`SDL_KMOD_CAPS`] | the Caps Lock key is down. |
/// | [`MODE`](SDL_Keymod::MODE) | [`SDL_KMOD_MODE`] | the !AltGr key is down. |
/// | [`SCROLL`](SDL_Keymod::SCROLL) | [`SDL_KMOD_SCROLL`] | the Scroll Lock key is down. |
/// | [`CTRL`](SDL_Keymod::CTRL) | [`SDL_KMOD_CTRL`] | Any Ctrl key is down. |
/// | [`SHIFT`](SDL_Keymod::SHIFT) | [`SDL_KMOD_SHIFT`] | Any Shift key is down. |
/// | [`ALT`](SDL_Keymod::ALT) | [`SDL_KMOD_ALT`] | Any Alt key is down. |
/// | [`GUI`](SDL_Keymod::GUI) | [`SDL_KMOD_GUI`] | Any GUI key is down. |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_Keymod(pub Uint16);

impl ::core::cmp::PartialEq<Uint16> for SDL_Keymod {
    #[inline(always)]
    fn eq(&self, other: &Uint16) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_Keymod> for Uint16 {
    #[inline(always)]
    fn eq(&self, other: &SDL_Keymod) -> bool {
        self == &other.0
    }
}

impl From<SDL_Keymod> for Uint16 {
    #[inline(always)]
    fn from(value: SDL_Keymod) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_Keymod {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_Keymod(")?;
        let all_bits = all_bits | Self::NONE.0;
        if (Self::NONE != 0 || self.0 == 0) && *self & Self::NONE == Self::NONE {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "NONE")?;
        }
        let all_bits = all_bits | Self::LSHIFT.0;
        if (Self::LSHIFT != 0 || self.0 == 0) && *self & Self::LSHIFT == Self::LSHIFT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "LSHIFT")?;
        }
        let all_bits = all_bits | Self::RSHIFT.0;
        if (Self::RSHIFT != 0 || self.0 == 0) && *self & Self::RSHIFT == Self::RSHIFT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "RSHIFT")?;
        }
        let all_bits = all_bits | Self::LEVEL5.0;
        if (Self::LEVEL5 != 0 || self.0 == 0) && *self & Self::LEVEL5 == Self::LEVEL5 {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "LEVEL5")?;
        }
        let all_bits = all_bits | Self::LCTRL.0;
        if (Self::LCTRL != 0 || self.0 == 0) && *self & Self::LCTRL == Self::LCTRL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "LCTRL")?;
        }
        let all_bits = all_bits | Self::RCTRL.0;
        if (Self::RCTRL != 0 || self.0 == 0) && *self & Self::RCTRL == Self::RCTRL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "RCTRL")?;
        }
        let all_bits = all_bits | Self::LALT.0;
        if (Self::LALT != 0 || self.0 == 0) && *self & Self::LALT == Self::LALT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "LALT")?;
        }
        let all_bits = all_bits | Self::RALT.0;
        if (Self::RALT != 0 || self.0 == 0) && *self & Self::RALT == Self::RALT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "RALT")?;
        }
        let all_bits = all_bits | Self::LGUI.0;
        if (Self::LGUI != 0 || self.0 == 0) && *self & Self::LGUI == Self::LGUI {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "LGUI")?;
        }
        let all_bits = all_bits | Self::RGUI.0;
        if (Self::RGUI != 0 || self.0 == 0) && *self & Self::RGUI == Self::RGUI {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "RGUI")?;
        }
        let all_bits = all_bits | Self::NUM.0;
        if (Self::NUM != 0 || self.0 == 0) && *self & Self::NUM == Self::NUM {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "NUM")?;
        }
        let all_bits = all_bits | Self::CAPS.0;
        if (Self::CAPS != 0 || self.0 == 0) && *self & Self::CAPS == Self::CAPS {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "CAPS")?;
        }
        let all_bits = all_bits | Self::MODE.0;
        if (Self::MODE != 0 || self.0 == 0) && *self & Self::MODE == Self::MODE {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MODE")?;
        }
        let all_bits = all_bits | Self::SCROLL.0;
        if (Self::SCROLL != 0 || self.0 == 0) && *self & Self::SCROLL == Self::SCROLL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "SCROLL")?;
        }
        let all_bits = all_bits | Self::CTRL.0;
        if (Self::CTRL != 0 || self.0 == 0) && *self & Self::CTRL == Self::CTRL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "CTRL")?;
        }
        let all_bits = all_bits | Self::SHIFT.0;
        if (Self::SHIFT != 0 || self.0 == 0) && *self & Self::SHIFT == Self::SHIFT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "SHIFT")?;
        }
        let all_bits = all_bits | Self::ALT.0;
        if (Self::ALT != 0 || self.0 == 0) && *self & Self::ALT == Self::ALT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "ALT")?;
        }
        let all_bits = all_bits | Self::GUI.0;
        if (Self::GUI != 0 || self.0 == 0) && *self & Self::GUI == Self::GUI {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "GUI")?;
        }

        if self.0 & !all_bits != 0 {
            if !first {
                write!(f, " | ")?;
            }
            write!(f, "{:#x}", self.0)?;
        } else if first {
            write!(f, "0")?;
        }
        write!(f, ")")
    }
}

impl ::core::ops::BitAnd for SDL_Keymod {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_Keymod {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_Keymod {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_Keymod {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_Keymod {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_Keymod {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_Keymod {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_Keymod {
    /// no modifier is applicable.
    pub const NONE: Self = Self((0x0000 as Uint16));
    /// the left Shift key is down.
    pub const LSHIFT: Self = Self((0x0001 as Uint16));
    /// the right Shift key is down.
    pub const RSHIFT: Self = Self((0x0002 as Uint16));
    /// the Level 5 Shift key is down.
    pub const LEVEL5: Self = Self((0x0004 as Uint16));
    /// the left Ctrl (Control) key is down.
    pub const LCTRL: Self = Self((0x0040 as Uint16));
    /// the right Ctrl (Control) key is down.
    pub const RCTRL: Self = Self((0x0080 as Uint16));
    /// the left Alt key is down.
    pub const LALT: Self = Self((0x0100 as Uint16));
    /// the right Alt key is down.
    pub const RALT: Self = Self((0x0200 as Uint16));
    /// the left GUI key (often the Windows key) is down.
    pub const LGUI: Self = Self((0x0400 as Uint16));
    /// the right GUI key (often the Windows key) is down.
    pub const RGUI: Self = Self((0x0800 as Uint16));
    /// the Num Lock key (may be located on an extended keypad) is down.
    pub const NUM: Self = Self((0x1000 as Uint16));
    /// the Caps Lock key is down.
    pub const CAPS: Self = Self((0x2000 as Uint16));
    /// the !AltGr key is down.
    pub const MODE: Self = Self((0x4000 as Uint16));
    /// the Scroll Lock key is down.
    pub const SCROLL: Self = Self((0x8000 as Uint16));
    /// Any Ctrl key is down.
    pub const CTRL: Self = Self((SDL_KMOD_LCTRL.0 | SDL_KMOD_RCTRL.0));
    /// Any Shift key is down.
    pub const SHIFT: Self = Self((SDL_KMOD_LSHIFT.0 | SDL_KMOD_RSHIFT.0));
    /// Any Alt key is down.
    pub const ALT: Self = Self((SDL_KMOD_LALT.0 | SDL_KMOD_RALT.0));
    /// Any GUI key is down.
    pub const GUI: Self = Self((SDL_KMOD_LGUI.0 | SDL_KMOD_RGUI.0));
}

/// no modifier is applicable.
pub const SDL_KMOD_NONE: SDL_Keymod = SDL_Keymod::NONE;
/// the left Shift key is down.
pub const SDL_KMOD_LSHIFT: SDL_Keymod = SDL_Keymod::LSHIFT;
/// the right Shift key is down.
pub const SDL_KMOD_RSHIFT: SDL_Keymod = SDL_Keymod::RSHIFT;
/// the Level 5 Shift key is down.
pub const SDL_KMOD_LEVEL5: SDL_Keymod = SDL_Keymod::LEVEL5;
/// the left Ctrl (Control) key is down.
pub const SDL_KMOD_LCTRL: SDL_Keymod = SDL_Keymod::LCTRL;
/// the right Ctrl (Control) key is down.
pub const SDL_KMOD_RCTRL: SDL_Keymod = SDL_Keymod::RCTRL;
/// the left Alt key is down.
pub const SDL_KMOD_LALT: SDL_Keymod = SDL_Keymod::LALT;
/// the right Alt key is down.
pub const SDL_KMOD_RALT: SDL_Keymod = SDL_Keymod::RALT;
/// the left GUI key (often the Windows key) is down.
pub const SDL_KMOD_LGUI: SDL_Keymod = SDL_Keymod::LGUI;
/// the right GUI key (often the Windows key) is down.
pub const SDL_KMOD_RGUI: SDL_Keymod = SDL_Keymod::RGUI;
/// the Num Lock key (may be located on an extended keypad) is down.
pub const SDL_KMOD_NUM: SDL_Keymod = SDL_Keymod::NUM;
/// the Caps Lock key is down.
pub const SDL_KMOD_CAPS: SDL_Keymod = SDL_Keymod::CAPS;
/// the !AltGr key is down.
pub const SDL_KMOD_MODE: SDL_Keymod = SDL_Keymod::MODE;
/// the Scroll Lock key is down.
pub const SDL_KMOD_SCROLL: SDL_Keymod = SDL_Keymod::SCROLL;
/// Any Ctrl key is down.
pub const SDL_KMOD_CTRL: SDL_Keymod = SDL_Keymod::CTRL;
/// Any Shift key is down.
pub const SDL_KMOD_SHIFT: SDL_Keymod = SDL_Keymod::SHIFT;
/// Any Alt key is down.
pub const SDL_KMOD_ALT: SDL_Keymod = SDL_Keymod::ALT;
/// Any GUI key is down.
pub const SDL_KMOD_GUI: SDL_Keymod = SDL_Keymod::GUI;

impl SDL_Keymod {
    /// Initialize a `SDL_Keymod` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint16) -> Self {
        Self(value)
    }
}

impl SDL_Keymod {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint16 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_Keymod {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::keycode::METADATA_SDL_Keymod;
}

#[cfg(doc)]
use crate::everything::*;
