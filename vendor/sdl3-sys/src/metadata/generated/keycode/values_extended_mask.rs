use super::*;

pub(super) const SDLK_EXTENDED_MASK: GroupValue = GroupValue {
            name: "SDLK_EXTENDED_MASK",
            short_name: "EXTENDED_MASK",
            doc: None,
            available_since: None,
        };

pub(super) const SDLK_SCANCODE_MASK: GroupValue = GroupValue {
            name: "SDLK_SCANCODE_MASK",
            short_name: "SCANCODE_MASK",
            doc: None,
            available_since: None,
        };

pub(super) const SDLK_UNKNOWN: GroupValue = GroupValue {
            name: "SDLK_UNKNOWN",
            short_name: "UNKNOWN",
            doc: Some("0\n"),
            available_since: None,
        };

pub(super) const SDLK_RETURN: GroupValue = GroupValue {
            name: "SDLK_RETURN",
            short_name: "RETURN",
            doc: Some("'\\r'\n"),
            available_since: None,
        };

pub(super) const SDLK_ESCAPE: GroupValue = GroupValue {
            name: "SDLK_ESCAPE",
            short_name: "ESCAPE",
            doc: Some("'\\x1B'\n"),
            available_since: None,
        };

pub(super) const SDLK_BACKSPACE: GroupValue = GroupValue {
            name: "SDLK_BACKSPACE",
            short_name: "BACKSPACE",
            doc: Some("'\\b'\n"),
            available_since: None,
        };

pub(super) const SDLK_TAB: GroupValue = GroupValue {
            name: "SDLK_TAB",
            short_name: "TAB",
            doc: Some("'\\t'\n"),
            available_since: None,
        };

pub(super) const SDLK_SPACE: GroupValue = GroupValue {
            name: "SDLK_SPACE",
            short_name: "SPACE",
            doc: Some("' '\n"),
            available_since: None,
        };

pub(super) const SDLK_EXCLAIM: GroupValue = GroupValue {
            name: "SDLK_EXCLAIM",
            short_name: "EXCLAIM",
            doc: Some("'!'\n"),
            available_since: None,
        };

pub(super) const SDLK_DBLAPOSTROPHE: GroupValue = GroupValue {
            name: "SDLK_DBLAPOSTROPHE",
            short_name: "DBLAPOSTROPHE",
            doc: Some("'\"'\n"),
            available_since: None,
        };

pub(super) const SDLK_HASH: GroupValue = GroupValue {
            name: "SDLK_HASH",
            short_name: "HASH",
            doc: Some("'#'\n"),
            available_since: None,
        };

pub(super) const SDLK_DOLLAR: GroupValue = GroupValue {
            name: "SDLK_DOLLAR",
            short_name: "DOLLAR",
            doc: Some("'$'\n"),
            available_since: None,
        };

pub(super) const SDLK_PERCENT: GroupValue = GroupValue {
            name: "SDLK_PERCENT",
            short_name: "PERCENT",
            doc: Some("'%'\n"),
            available_since: None,
        };

pub(super) const SDLK_AMPERSAND: GroupValue = GroupValue {
            name: "SDLK_AMPERSAND",
            short_name: "AMPERSAND",
            doc: Some("'&'\n"),
            available_since: None,
        };

pub(super) const SDLK_APOSTROPHE: GroupValue = GroupValue {
            name: "SDLK_APOSTROPHE",
            short_name: "APOSTROPHE",
            doc: Some("'\\''\n"),
            available_since: None,
        };

pub(super) const SDLK_LEFTPAREN: GroupValue = GroupValue {
            name: "SDLK_LEFTPAREN",
            short_name: "LEFTPAREN",
            doc: Some("'('\n"),
            available_since: None,
        };

pub(super) const SDLK_RIGHTPAREN: GroupValue = GroupValue {
            name: "SDLK_RIGHTPAREN",
            short_name: "RIGHTPAREN",
            doc: Some("')'\n"),
            available_since: None,
        };

pub(super) const SDLK_ASTERISK: GroupValue = GroupValue {
            name: "SDLK_ASTERISK",
            short_name: "ASTERISK",
            doc: Some("'*'\n"),
            available_since: None,
        };

pub(super) const SDLK_PLUS: GroupValue = GroupValue {
            name: "SDLK_PLUS",
            short_name: "PLUS",
            doc: Some("'+'\n"),
            available_since: None,
        };

pub(super) const SDLK_COMMA: GroupValue = GroupValue {
            name: "SDLK_COMMA",
            short_name: "COMMA",
            doc: Some("','\n"),
            available_since: None,
        };

pub(super) const SDLK_MINUS: GroupValue = GroupValue {
            name: "SDLK_MINUS",
            short_name: "MINUS",
            doc: Some("'-'\n"),
            available_since: None,
        };

pub(super) const SDLK_PERIOD: GroupValue = GroupValue {
            name: "SDLK_PERIOD",
            short_name: "PERIOD",
            doc: Some("'.'\n"),
            available_since: None,
        };

pub(super) const SDLK_SLASH: GroupValue = GroupValue {
            name: "SDLK_SLASH",
            short_name: "SLASH",
            doc: Some("'/'\n"),
            available_since: None,
        };

pub(super) const SDLK_0: GroupValue = GroupValue {
            name: "SDLK_0",
            short_name: "_0",
            doc: Some("'0'\n"),
            available_since: None,
        };

pub(super) const SDLK_1: GroupValue = GroupValue {
            name: "SDLK_1",
            short_name: "_1",
            doc: Some("'1'\n"),
            available_since: None,
        };

pub(super) const SDLK_2: GroupValue = GroupValue {
            name: "SDLK_2",
            short_name: "_2",
            doc: Some("'2'\n"),
            available_since: None,
        };

pub(super) const SDLK_3: GroupValue = GroupValue {
            name: "SDLK_3",
            short_name: "_3",
            doc: Some("'3'\n"),
            available_since: None,
        };

pub(super) const SDLK_4: GroupValue = GroupValue {
            name: "SDLK_4",
            short_name: "_4",
            doc: Some("'4'\n"),
            available_since: None,
        };

pub(super) const SDLK_5: GroupValue = GroupValue {
            name: "SDLK_5",
            short_name: "_5",
            doc: Some("'5'\n"),
            available_since: None,
        };

pub(super) const SDLK_6: GroupValue = GroupValue {
            name: "SDLK_6",
            short_name: "_6",
            doc: Some("'6'\n"),
            available_since: None,
        };

pub(super) const SDLK_7: GroupValue = GroupValue {
            name: "SDLK_7",
            short_name: "_7",
            doc: Some("'7'\n"),
            available_since: None,
        };

pub(super) const SDLK_8: GroupValue = GroupValue {
            name: "SDLK_8",
            short_name: "_8",
            doc: Some("'8'\n"),
            available_since: None,
        };

pub(super) const SDLK_9: GroupValue = GroupValue {
            name: "SDLK_9",
            short_name: "_9",
            doc: Some("'9'\n"),
            available_since: None,
        };

pub(super) const SDLK_COLON: GroupValue = GroupValue {
            name: "SDLK_COLON",
            short_name: "COLON",
            doc: Some("':'\n"),
            available_since: None,
        };

pub(super) const SDLK_SEMICOLON: GroupValue = GroupValue {
            name: "SDLK_SEMICOLON",
            short_name: "SEMICOLON",
            doc: Some("';'\n"),
            available_since: None,
        };

pub(super) const SDLK_LESS: GroupValue = GroupValue {
            name: "SDLK_LESS",
            short_name: "LESS",
            doc: Some("'<'\n"),
            available_since: None,
        };

pub(super) const SDLK_EQUALS: GroupValue = GroupValue {
            name: "SDLK_EQUALS",
            short_name: "EQUALS",
            doc: Some("'='\n"),
            available_since: None,
        };

pub(super) const SDLK_GREATER: GroupValue = GroupValue {
            name: "SDLK_GREATER",
            short_name: "GREATER",
            doc: Some("'>'\n"),
            available_since: None,
        };

pub(super) const SDLK_QUESTION: GroupValue = GroupValue {
            name: "SDLK_QUESTION",
            short_name: "QUESTION",
            doc: Some("'?'\n"),
            available_since: None,
        };

pub(super) const SDLK_AT: GroupValue = GroupValue {
            name: "SDLK_AT",
            short_name: "AT",
            doc: Some("'@'\n"),
            available_since: None,
        };

pub(super) const SDLK_LEFTBRACKET: GroupValue = GroupValue {
            name: "SDLK_LEFTBRACKET",
            short_name: "LEFTBRACKET",
            doc: Some("'['\n"),
            available_since: None,
        };

pub(super) const SDLK_BACKSLASH: GroupValue = GroupValue {
            name: "SDLK_BACKSLASH",
            short_name: "BACKSLASH",
            doc: Some("'\\\\'\n"),
            available_since: None,
        };

pub(super) const SDLK_RIGHTBRACKET: GroupValue = GroupValue {
            name: "SDLK_RIGHTBRACKET",
            short_name: "RIGHTBRACKET",
            doc: Some("']'\n"),
            available_since: None,
        };

pub(super) const SDLK_CARET: GroupValue = GroupValue {
            name: "SDLK_CARET",
            short_name: "CARET",
            doc: Some("'^'\n"),
            available_since: None,
        };

pub(super) const SDLK_UNDERSCORE: GroupValue = GroupValue {
            name: "SDLK_UNDERSCORE",
            short_name: "UNDERSCORE",
            doc: Some("'_'\n"),
            available_since: None,
        };

pub(super) const SDLK_GRAVE: GroupValue = GroupValue {
            name: "SDLK_GRAVE",
            short_name: "GRAVE",
            doc: Some("'`'\n"),
            available_since: None,
        };

pub(super) const SDLK_A: GroupValue = GroupValue {
            name: "SDLK_A",
            short_name: "A",
            doc: Some("'a'\n"),
            available_since: None,
        };

pub(super) const SDLK_B: GroupValue = GroupValue {
            name: "SDLK_B",
            short_name: "B",
            doc: Some("'b'\n"),
            available_since: None,
        };

pub(super) const SDLK_C: GroupValue = GroupValue {
            name: "SDLK_C",
            short_name: "C",
            doc: Some("'c'\n"),
            available_since: None,
        };

pub(super) const SDLK_D: GroupValue = GroupValue {
            name: "SDLK_D",
            short_name: "D",
            doc: Some("'d'\n"),
            available_since: None,
        };

pub(super) const SDLK_E: GroupValue = GroupValue {
            name: "SDLK_E",
            short_name: "E",
            doc: Some("'e'\n"),
            available_since: None,
        };

pub(super) const SDLK_F: GroupValue = GroupValue {
            name: "SDLK_F",
            short_name: "F",
            doc: Some("'f'\n"),
            available_since: None,
        };

pub(super) const SDLK_G: GroupValue = GroupValue {
            name: "SDLK_G",
            short_name: "G",
            doc: Some("'g'\n"),
            available_since: None,
        };

pub(super) const SDLK_H: GroupValue = GroupValue {
            name: "SDLK_H",
            short_name: "H",
            doc: Some("'h'\n"),
            available_since: None,
        };

pub(super) const SDLK_I: GroupValue = GroupValue {
            name: "SDLK_I",
            short_name: "I",
            doc: Some("'i'\n"),
            available_since: None,
        };

pub(super) const SDLK_J: GroupValue = GroupValue {
            name: "SDLK_J",
            short_name: "J",
            doc: Some("'j'\n"),
            available_since: None,
        };

pub(super) const SDLK_K: GroupValue = GroupValue {
            name: "SDLK_K",
            short_name: "K",
            doc: Some("'k'\n"),
            available_since: None,
        };

pub(super) const SDLK_L: GroupValue = GroupValue {
            name: "SDLK_L",
            short_name: "L",
            doc: Some("'l'\n"),
            available_since: None,
        };

pub(super) const SDLK_M: GroupValue = GroupValue {
            name: "SDLK_M",
            short_name: "M",
            doc: Some("'m'\n"),
            available_since: None,
        };

pub(super) const SDLK_N: GroupValue = GroupValue {
            name: "SDLK_N",
            short_name: "N",
            doc: Some("'n'\n"),
            available_since: None,
        };

pub(super) const SDLK_O: GroupValue = GroupValue {
            name: "SDLK_O",
            short_name: "O",
            doc: Some("'o'\n"),
            available_since: None,
        };

pub(super) const SDLK_P: GroupValue = GroupValue {
            name: "SDLK_P",
            short_name: "P",
            doc: Some("'p'\n"),
            available_since: None,
        };

pub(super) const SDLK_Q: GroupValue = GroupValue {
            name: "SDLK_Q",
            short_name: "Q",
            doc: Some("'q'\n"),
            available_since: None,
        };

pub(super) const SDLK_R: GroupValue = GroupValue {
            name: "SDLK_R",
            short_name: "R",
            doc: Some("'r'\n"),
            available_since: None,
        };

pub(super) const SDLK_S: GroupValue = GroupValue {
            name: "SDLK_S",
            short_name: "S",
            doc: Some("'s'\n"),
            available_since: None,
        };

pub(super) const SDLK_T: GroupValue = GroupValue {
            name: "SDLK_T",
            short_name: "T",
            doc: Some("'t'\n"),
            available_since: None,
        };

pub(super) const SDLK_U: GroupValue = GroupValue {
            name: "SDLK_U",
            short_name: "U",
            doc: Some("'u'\n"),
            available_since: None,
        };

pub(super) const SDLK_V: GroupValue = GroupValue {
            name: "SDLK_V",
            short_name: "V",
            doc: Some("'v'\n"),
            available_since: None,
        };

pub(super) const SDLK_W: GroupValue = GroupValue {
            name: "SDLK_W",
            short_name: "W",
            doc: Some("'w'\n"),
            available_since: None,
        };

pub(super) const SDLK_X: GroupValue = GroupValue {
            name: "SDLK_X",
            short_name: "X",
            doc: Some("'x'\n"),
            available_since: None,
        };

pub(super) const SDLK_Y: GroupValue = GroupValue {
            name: "SDLK_Y",
            short_name: "Y",
            doc: Some("'y'\n"),
            available_since: None,
        };

pub(super) const SDLK_Z: GroupValue = GroupValue {
            name: "SDLK_Z",
            short_name: "Z",
            doc: Some("'z'\n"),
            available_since: None,
        };

pub(super) const SDLK_LEFTBRACE: GroupValue = GroupValue {
            name: "SDLK_LEFTBRACE",
            short_name: "LEFTBRACE",
            doc: Some("'{'\n"),
            available_since: None,
        };

pub(super) const SDLK_PIPE: GroupValue = GroupValue {
            name: "SDLK_PIPE",
            short_name: "PIPE",
            doc: Some("'|'\n"),
            available_since: None,
        };

pub(super) const SDLK_RIGHTBRACE: GroupValue = GroupValue {
            name: "SDLK_RIGHTBRACE",
            short_name: "RIGHTBRACE",
            doc: Some("'}'\n"),
            available_since: None,
        };

pub(super) const SDLK_TILDE: GroupValue = GroupValue {
            name: "SDLK_TILDE",
            short_name: "TILDE",
            doc: Some("'~'\n"),
            available_since: None,
        };

pub(super) const SDLK_DELETE: GroupValue = GroupValue {
            name: "SDLK_DELETE",
            short_name: "DELETE",
            doc: Some("'\\x7F'\n"),
            available_since: None,
        };

pub(super) const SDLK_PLUSMINUS: GroupValue = GroupValue {
            name: "SDLK_PLUSMINUS",
            short_name: "PLUSMINUS",
            doc: Some("'\\xB1'\n"),
            available_since: None,
        };

pub(super) const SDLK_CAPSLOCK: GroupValue = GroupValue {
            name: "SDLK_CAPSLOCK",
            short_name: "CAPSLOCK",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_CAPSLOCK`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F1: GroupValue = GroupValue {
            name: "SDLK_F1",
            short_name: "F1",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F1`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F2: GroupValue = GroupValue {
            name: "SDLK_F2",
            short_name: "F2",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F2`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F3: GroupValue = GroupValue {
            name: "SDLK_F3",
            short_name: "F3",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F3`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F4: GroupValue = GroupValue {
            name: "SDLK_F4",
            short_name: "F4",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F4`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F5: GroupValue = GroupValue {
            name: "SDLK_F5",
            short_name: "F5",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F5`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F6: GroupValue = GroupValue {
            name: "SDLK_F6",
            short_name: "F6",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F6`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F7: GroupValue = GroupValue {
            name: "SDLK_F7",
            short_name: "F7",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F7`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F8: GroupValue = GroupValue {
            name: "SDLK_F8",
            short_name: "F8",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F8`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F9: GroupValue = GroupValue {
            name: "SDLK_F9",
            short_name: "F9",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F9`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F10: GroupValue = GroupValue {
            name: "SDLK_F10",
            short_name: "F10",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F10`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F11: GroupValue = GroupValue {
            name: "SDLK_F11",
            short_name: "F11",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F11`])\n"),
            available_since: None,
        };

pub(super) const SDLK_F12: GroupValue = GroupValue {
            name: "SDLK_F12",
            short_name: "F12",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_F12`])\n"),
            available_since: None,
        };

pub(super) const SDLK_PRINTSCREEN: GroupValue = GroupValue {
            name: "SDLK_PRINTSCREEN",
            short_name: "PRINTSCREEN",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_PRINTSCREEN`])\n"),
            available_since: None,
        };

pub(super) const SDLK_SCROLLLOCK: GroupValue = GroupValue {
            name: "SDLK_SCROLLLOCK",
            short_name: "SCROLLLOCK",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_SCROLLLOCK`])\n"),
            available_since: None,
        };

pub(super) const SDLK_PAUSE: GroupValue = GroupValue {
            name: "SDLK_PAUSE",
            short_name: "PAUSE",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_PAUSE`])\n"),
            available_since: None,
        };

pub(super) const SDLK_INSERT: GroupValue = GroupValue {
            name: "SDLK_INSERT",
            short_name: "INSERT",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_INSERT`])\n"),
            available_since: None,
        };

pub(super) const SDLK_HOME: GroupValue = GroupValue {
            name: "SDLK_HOME",
            short_name: "HOME",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_HOME`])\n"),
            available_since: None,
        };

pub(super) const SDLK_PAGEUP: GroupValue = GroupValue {
            name: "SDLK_PAGEUP",
            short_name: "PAGEUP",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_PAGEUP`])\n"),
            available_since: None,
        };

pub(super) const SDLK_END: GroupValue = GroupValue {
            name: "SDLK_END",
            short_name: "END",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_END`])\n"),
            available_since: None,
        };

pub(super) const SDLK_PAGEDOWN: GroupValue = GroupValue {
            name: "SDLK_PAGEDOWN",
            short_name: "PAGEDOWN",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_PAGEDOWN`])\n"),
            available_since: None,
        };

pub(super) const SDLK_RIGHT: GroupValue = GroupValue {
            name: "SDLK_RIGHT",
            short_name: "RIGHT",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_RIGHT`])\n"),
            available_since: None,
        };

pub(super) const SDLK_LEFT: GroupValue = GroupValue {
            name: "SDLK_LEFT",
            short_name: "LEFT",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_LEFT`])\n"),
            available_since: None,
        };

pub(super) const SDLK_DOWN: GroupValue = GroupValue {
            name: "SDLK_DOWN",
            short_name: "DOWN",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_DOWN`])\n"),
            available_since: None,
        };

pub(super) const SDLK_UP: GroupValue = GroupValue {
            name: "SDLK_UP",
            short_name: "UP",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_UP`])\n"),
            available_since: None,
        };

pub(super) const SDLK_NUMLOCKCLEAR: GroupValue = GroupValue {
            name: "SDLK_NUMLOCKCLEAR",
            short_name: "NUMLOCKCLEAR",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_NUMLOCKCLEAR`])\n"),
            available_since: None,
        };

pub(super) const SDLK_KP_DIVIDE: GroupValue = GroupValue {
            name: "SDLK_KP_DIVIDE",
            short_name: "KP_DIVIDE",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_KP_DIVIDE`])\n"),
            available_since: None,
        };

pub(super) const SDLK_KP_MULTIPLY: GroupValue = GroupValue {
            name: "SDLK_KP_MULTIPLY",
            short_name: "KP_MULTIPLY",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_KP_MULTIPLY`])\n"),
            available_since: None,
        };

pub(super) const SDLK_KP_MINUS: GroupValue = GroupValue {
            name: "SDLK_KP_MINUS",
            short_name: "KP_MINUS",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_KP_MINUS`])\n"),
            available_since: None,
        };

pub(super) const SDLK_KP_PLUS: GroupValue = GroupValue {
            name: "SDLK_KP_PLUS",
            short_name: "KP_PLUS",
            doc: Some("SDL_SCANCODE_TO_KEYCODE([`SDL_SCANCODE_KP_PLUS`])\n"),
            available_since: None,
        };
