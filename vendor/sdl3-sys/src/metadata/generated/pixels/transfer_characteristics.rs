pub const METADATA_SDL_TransferCharacteristics: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_TransferCharacteristics",
    short_name: "TransferCharacteristics",
    doc: Some(
        "Colorspace transfer characteristics.\n\nThese are as described by <https://www.itu.int/rec/T-REC-H.273-201612-S/en>\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_UNKNOWN",
            short_name: "UNKNOWN",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_BT709",
            short_name: "BT709",
            doc: Some("Rec. ITU-R BT.709-6 / ITU-R BT1361\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_UNSPECIFIED",
            short_name: "UNSPECIFIED",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_GAMMA22",
            short_name: "GAMMA22",
            doc: Some("ITU-R BT.470-6 System M / ITU-R BT1700 625 PAL & SECAM\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_GAMMA28",
            short_name: "GAMMA28",
            doc: Some("ITU-R BT.470-6 System B, G\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_BT601",
            short_name: "BT601",
            doc: Some("SMPTE ST 170M / ITU-R BT.601-7 525 or 625\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_SMPTE240",
            short_name: "SMPTE240",
            doc: Some("SMPTE ST 240M\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_LINEAR",
            short_name: "LINEAR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_LOG100",
            short_name: "LOG100",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_LOG100_SQRT10",
            short_name: "LOG100_SQRT10",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_IEC61966",
            short_name: "IEC61966",
            doc: Some("IEC 61966-2-4\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_BT1361",
            short_name: "BT1361",
            doc: Some("ITU-R BT1361 Extended Colour Gamut\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_SRGB",
            short_name: "SRGB",
            doc: Some("IEC 61966-2-1 (sRGB or sYCC)\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_BT2020_10BIT",
            short_name: "BT2020_10BIT",
            doc: Some("ITU-R BT2020 for 10-bit system\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_BT2020_12BIT",
            short_name: "BT2020_12BIT",
            doc: Some("ITU-R BT2020 for 12-bit system\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_PQ",
            short_name: "PQ",
            doc: Some("SMPTE ST 2084 for 10-, 12-, 14- and 16-bit systems\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_SMPTE428",
            short_name: "SMPTE428",
            doc: Some("SMPTE ST 428-1\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_HLG",
            short_name: "HLG",
            doc: Some("ARIB STD-B67, known as \"hybrid log-gamma\" (HLG)\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_TRANSFER_CHARACTERISTICS_CUSTOM",
            short_name: "CUSTOM",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_MatrixCoefficients: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_MatrixCoefficients",
    short_name: "MatrixCoefficients",
    doc: Some(
        "Colorspace matrix coefficients.\n\nThese are as described by <https://www.itu.int/rec/T-REC-H.273-201612-S/en>\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_IDENTITY",
            short_name: "IDENTITY",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_BT709",
            short_name: "BT709",
            doc: Some("ITU-R BT.709-6\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_UNSPECIFIED",
            short_name: "UNSPECIFIED",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_FCC",
            short_name: "FCC",
            doc: Some("US FCC Title 47\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_BT470BG",
            short_name: "BT470BG",
            doc: Some(
                "ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625, functionally the same as [`SDL_MATRIX_COEFFICIENTS_BT601`]\n",
            ),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_BT601",
            short_name: "BT601",
            doc: Some("ITU-R BT.601-7 525\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_SMPTE240",
            short_name: "SMPTE240",
            doc: Some("SMPTE 240M\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_YCGCO",
            short_name: "YCGCO",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_BT2020_NCL",
            short_name: "BT2020_NCL",
            doc: Some("ITU-R BT.2020-2 non-constant luminance\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_BT2020_CL",
            short_name: "BT2020_CL",
            doc: Some("ITU-R BT.2020-2 constant luminance\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_SMPTE2085",
            short_name: "SMPTE2085",
            doc: Some("SMPTE ST 2085\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_NCL",
            short_name: "CHROMA_DERIVED_NCL",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_CL",
            short_name: "CHROMA_DERIVED_CL",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_ICTCP",
            short_name: "ICTCP",
            doc: Some("ITU-R BT.2100-0 ICTCP\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_MATRIX_COEFFICIENTS_CUSTOM",
            short_name: "CUSTOM",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_ChromaLocation: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_ChromaLocation",
    short_name: "ChromaLocation",
    doc: Some(
        "Colorspace chroma sample location.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_CHROMA_LOCATION_NONE",
            short_name: "NONE",
            doc: Some("RGB, no chroma sampling\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_CHROMA_LOCATION_LEFT",
            short_name: "LEFT",
            doc: Some(
                "In MPEG-2, MPEG-4, and AVC, Cb and Cr are taken on midpoint of the left-edge of the 2x2 square. In other words, they have the same horizontal location as the top-left pixel, but is shifted one-half pixel down vertically.\n",
            ),
            available_since: None,
        },
        GroupValue {
            name: "SDL_CHROMA_LOCATION_CENTER",
            short_name: "CENTER",
            doc: Some(
                "In JPEG/JFIF, H.261, and MPEG-1, Cb and Cr are taken at the center of the 2x2 square. In other words, they are offset one-half pixel to the right and one-half pixel down compared to the top-left pixel.\n",
            ),
            available_since: None,
        },
        GroupValue {
            name: "SDL_CHROMA_LOCATION_TOPLEFT",
            short_name: "TOPLEFT",
            doc: Some(
                "In HEVC for BT.2020 and BT.2100 content (in particular on Blu-rays), Cb and Cr are sampled at the same location as the group's top-left Y pixel (\"co-sited\", \"co-located\").\n",
            ),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_Colorspace: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_Colorspace",
    short_name: "Colorspace",
    doc: Some(
        "Colorspace definitions.\n\nSince similar colorspaces may vary in their details (matrix, transfer\nfunction, etc.), this is not an exhaustive list, but rather a\nrepresentative sample of the kinds of colorspaces supported in SDL.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_ColorPrimaries`]\n- [`SDL_ColorRange`]\n- [`SDL_ColorType`]\n- [`SDL_MatrixCoefficients`]\n- [`SDL_TransferCharacteristics`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_COLORSPACE_UNKNOWN",
            short_name: "UNKNOWN",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_SRGB",
            short_name: "SRGB",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_SRGB_LINEAR",
            short_name: "SRGB_LINEAR",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_HDR10",
            short_name: "HDR10",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_JPEG",
            short_name: "JPEG",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_NONE_P709_X601\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_BT601_LIMITED",
            short_name: "BT601_LIMITED",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_BT601_FULL",
            short_name: "BT601_FULL",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_BT709_LIMITED",
            short_name: "BT709_LIMITED",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_BT709_FULL",
            short_name: "BT709_FULL",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_BT2020_LIMITED",
            short_name: "BT2020_LIMITED",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P2020\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_BT2020_FULL",
            short_name: "BT2020_FULL",
            doc: Some("Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P2020\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_RGB_DEFAULT",
            short_name: "RGB_DEFAULT",
            doc: Some("The default colorspace for RGB surfaces if no colorspace is specified\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_COLORSPACE_YUV_DEFAULT",
            short_name: "YUV_DEFAULT",
            doc: Some("The default colorspace for YUV surfaces if no colorspace is specified\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_Color: Struct = Struct {
    module: "pixels",
    kind: StructKind::Struct,
    name: "SDL_Color",
    doc: Some(
        "A structure that represents a color as RGBA components.\n\nThe bits of this structure can be directly reinterpreted as an\ninteger-packed color which uses the [`SDL_PIXELFORMAT_RGBA32`] format\n([`SDL_PIXELFORMAT_ABGR8888`] on little-endian systems and\n[`SDL_PIXELFORMAT_RGBA8888`] on big-endian systems).\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "g",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "b",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "a",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
    ],
};
pub const METADATA_SDL_FColor: Struct = Struct {
    module: "pixels",
    kind: StructKind::Struct,
    name: "SDL_FColor",
    doc: Some(
        "The bits of this structure can be directly reinterpreted as a float-packed\ncolor which uses the [`SDL_PIXELFORMAT_RGBA128_FLOAT`] format\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r",
            doc: None,
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "g",
            doc: None,
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "b",
            doc: None,
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "a",
            doc: None,
            available_since: None,
            ty: "::core::ffi::c_float",
        },
    ],
};
pub const METADATA_SDL_Palette: Struct = Struct {
    module: "pixels",
    kind: StructKind::Struct,
    name: "SDL_Palette",
    doc: Some(
        "A set of indexed colors representing a palette.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_SetPaletteColors`]\n\n## Notes for `sdl3-sys`\nThis struct can't be created manually. Use the corresponding SDL functions.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "ncolors",
            doc: Some("number of elements in `colors`.\n"),
            available_since: None,
            ty: "::core::ffi::c_int",
        },
        Field {
            name: "colors",
            doc: Some("an array of colors, `ncolors` long.\n"),
            available_since: None,
            ty: "*mut SDL_Color",
        },
        Field {
            name: "version",
            doc: Some("internal use only, do not touch.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "refcount",
            doc: Some("internal use only, do not touch.\n"),
            available_since: None,
            ty: "::core::ffi::c_int",
        },
    ],
};
pub const METADATA_SDL_PixelFormatDetails: Struct = Struct {
    module: "pixels",
    kind: StructKind::Struct,
    name: "SDL_PixelFormatDetails",
    doc: Some(
        "Details about the format of a pixel.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "format",
            doc: None,
            available_since: None,
            ty: "SDL_PixelFormat",
        },
        Field {
            name: "bits_per_pixel",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "bytes_per_pixel",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "padding",
            doc: None,
            available_since: None,
            ty: "[Uint8; 2]",
        },
        Field {
            name: "Rmask",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "Gmask",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "Bmask",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "Amask",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "Rbits",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Gbits",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Bbits",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Abits",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Rshift",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Gshift",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Bshift",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "Ashift",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
    ],
};
