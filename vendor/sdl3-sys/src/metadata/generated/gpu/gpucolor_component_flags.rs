pub const METADATA_SDL_GPUColorComponentFlags: Group = Group {
    module: "gpu",
    kind: GroupKind::Flags,
    name: "SDL_GPUColorComponentFlags",
    short_name: "GPUColorComponentFlags",
    doc: Some(
        "Specifies which color components are written in a graphics pipeline.\n\n## Availability\nThis datatype is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_COLORCOMPONENT_R",
            short_name: "R",
            doc: Some("the red component\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COLORCOMPONENT_G",
            short_name: "G",
            doc: Some("the green component\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COLORCOMPONENT_B",
            short_name: "B",
            doc: Some("the blue component\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COLORCOMPONENT_A",
            short_name: "A",
            doc: Some("the alpha component\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUFilter: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUFilter",
    short_name: "GPUFilter",
    doc: Some(
        "Specifies a filter operation used by a sampler.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUSampler`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_FILTER_NEAREST",
            short_name: "NEAREST",
            doc: Some("Point filtering.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_FILTER_LINEAR",
            short_name: "LINEAR",
            doc: Some("Linear filtering.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUSamplerMipmapMode: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUSamplerMipmapMode",
    short_name: "GPUSamplerMipmapMode",
    doc: Some(
        "Specifies a mipmap mode used by a sampler.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUSampler`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_SAMPLERMIPMAPMODE_NEAREST",
            short_name: "NEAREST",
            doc: Some("Point filtering.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SAMPLERMIPMAPMODE_LINEAR",
            short_name: "LINEAR",
            doc: Some("Linear filtering.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUSamplerAddressMode: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUSamplerAddressMode",
    short_name: "GPUSamplerAddressMode",
    doc: Some(
        "Specifies behavior of texture sampling when the coordinates exceed the 0-1\nrange.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUSampler`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_SAMPLERADDRESSMODE_REPEAT",
            short_name: "REPEAT",
            doc: Some("Specifies that the coordinates will wrap around.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SAMPLERADDRESSMODE_MIRRORED_REPEAT",
            short_name: "MIRRORED_REPEAT",
            doc: Some("Specifies that the coordinates will wrap around mirrored.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE",
            short_name: "CLAMP_TO_EDGE",
            doc: Some("Specifies that the coordinates will clamp to the 0-1 range.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUPresentMode: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUPresentMode",
    short_name: "GPUPresentMode",
    doc: Some(
        "Specifies the timing that will be used to present swapchain textures to the\nOS.\n\nVSYNC mode will always be supported. IMMEDIATE and MAILBOX modes may not be\nsupported on certain systems.\n\nIt is recommended to query [`SDL_WindowSupportsGPUPresentMode`] after claiming\nthe window if you wish to change the present mode to IMMEDIATE or MAILBOX.\n\n- VSYNC: Waits for vblank before presenting. No tearing is possible. If\nthere is a pending image to present, the new image is enqueued for\npresentation. Disallows tearing at the cost of visual latency.\n- IMMEDIATE: Immediately presents. Lowest latency option, but tearing may\noccur.\n- MAILBOX: Waits for vblank before presenting. No tearing is possible. If\nthere is a pending image to present, the pending image is replaced by the\nnew image. Similar to VSYNC, but with reduced visual latency.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_SetGPUSwapchainParameters`]\n- [`SDL_WindowSupportsGPUPresentMode`]\n- [`SDL_WaitAndAcquireGPUSwapchainTexture`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_PRESENTMODE_VSYNC",
            short_name: "VSYNC",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_PRESENTMODE_IMMEDIATE",
            short_name: "IMMEDIATE",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_PRESENTMODE_MAILBOX",
            short_name: "MAILBOX",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUSwapchainComposition: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUSwapchainComposition",
    short_name: "GPUSwapchainComposition",
    doc: Some(
        "Specifies the texture format and colorspace of the swapchain textures.\n\nSDR will always be supported. Other compositions may not be supported on\ncertain systems.\n\nIt is recommended to query [`SDL_WindowSupportsGPUSwapchainComposition`] after\nclaiming the window if you wish to change the swapchain composition from\nSDR.\n\n- SDR: B8G8R8A8 or R8G8B8A8 swapchain. Pixel values are in sRGB encoding.\n- SDR_LINEAR: B8G8R8A8_SRGB or R8G8B8A8_SRGB swapchain. Pixel values are\nstored in memory in sRGB encoding but accessed in shaders in \"linear\nsRGB\" encoding which is sRGB but with a linear transfer function.\n- HDR_EXTENDED_LINEAR: R16G16B16A16_FLOAT swapchain. Pixel values are in\nextended linear sRGB encoding and permits values outside of the \\[0, 1\\]\nrange.\n- HDR10_ST2084: A2R10G10B10 or A2B10G10R10 swapchain. Pixel values are in\nBT.2020 ST2084 (PQ) encoding.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_SetGPUSwapchainParameters`]\n- [`SDL_WindowSupportsGPUSwapchainComposition`]\n- [`SDL_WaitAndAcquireGPUSwapchainTexture`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_SWAPCHAINCOMPOSITION_SDR",
            short_name: "SDR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SWAPCHAINCOMPOSITION_SDR_LINEAR",
            short_name: "SDR_LINEAR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SWAPCHAINCOMPOSITION_HDR_EXTENDED_LINEAR",
            short_name: "HDR_EXTENDED_LINEAR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SWAPCHAINCOMPOSITION_HDR10_ST2084",
            short_name: "HDR10_ST2084",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUViewport: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUViewport",
    doc: Some(
        "A structure specifying a viewport.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_SetGPUViewport`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "x",
            doc: Some("The left offset of the viewport.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some("The top offset of the viewport.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "w",
            doc: Some("The width of the viewport.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "h",
            doc: Some("The height of the viewport.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "min_depth",
            doc: Some("The minimum depth of the viewport.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "max_depth",
            doc: Some("The maximum depth of the viewport.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
    ],
};
pub const METADATA_SDL_GPUTextureTransferInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTextureTransferInfo",
    doc: Some(
        "A structure specifying parameters related to transferring data to or from a\ntexture.\n\nIf either of `pixels_per_row` or `rows_per_layer` is zero, then width and\nheight of passed [`SDL_GPUTextureRegion`] to [`SDL_UploadToGPUTexture`] or\n[`SDL_DownloadFromGPUTexture`] are used as default values respectively and data\nis considered to be tightly packed.\n\n**WARNING**: On some older/integrated hardware, Direct3D 12 requires\ntexture data row pitch to be 256 byte aligned, and offsets to be aligned to\n512 bytes. If they are not, SDL will make a temporary copy of the data that\nis properly aligned, but this adds overhead to the transfer process. Apps\ncan avoid this by aligning their data appropriately, or using a different\nGPU backend than Direct3D 12.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_UploadToGPUTexture`]\n- [`SDL_DownloadFromGPUTexture`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "transfer_buffer",
            doc: Some("The transfer buffer used in the transfer operation.\n"),
            available_since: None,
            ty: "*mut SDL_GPUTransferBuffer",
        },
        Field {
            name: "offset",
            doc: Some("The starting byte of the image data in the transfer buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "pixels_per_row",
            doc: Some("The number of pixels from one row to the next.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "rows_per_layer",
            doc: Some("The number of rows from one layer/depth-slice to the next.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUTransferBufferLocation: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTransferBufferLocation",
    doc: Some(
        "A structure specifying a location in a transfer buffer.\n\nUsed when transferring buffer data to or from a transfer buffer.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_UploadToGPUBuffer`]\n- [`SDL_DownloadFromGPUBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "transfer_buffer",
            doc: Some("The transfer buffer used in the transfer operation.\n"),
            available_since: None,
            ty: "*mut SDL_GPUTransferBuffer",
        },
        Field {
            name: "offset",
            doc: Some("The starting byte of the buffer data in the transfer buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUTextureLocation: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTextureLocation",
    doc: Some(
        "A structure specifying a location in a texture.\n\nUsed when copying data from one texture to another.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CopyGPUTextureToTexture`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some("The texture used in the copy operation.\n"),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "mip_level",
            doc: Some("The mip level index of the location.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "layer",
            doc: Some("The layer index of the location.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "x",
            doc: Some("The left offset of the location.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "y",
            doc: Some("The top offset of the location.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "z",
            doc: Some("The front offset of the location.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUTextureRegion: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTextureRegion",
    doc: Some(
        "A structure specifying a region of a texture.\n\nUsed when transferring data to or from a texture.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_UploadToGPUTexture`]\n- [`SDL_DownloadFromGPUTexture`]\n- [`SDL_CreateGPUTexture`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some("The texture used in the copy operation.\n"),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "mip_level",
            doc: Some("The mip level index to transfer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "layer",
            doc: Some("The layer index to transfer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "x",
            doc: Some("The left offset of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "y",
            doc: Some("The top offset of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "z",
            doc: Some("The front offset of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "w",
            doc: Some("The width of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "h",
            doc: Some("The height of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "d",
            doc: Some("The depth of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUBlitRegion: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUBlitRegion",
    doc: Some(
        "A structure specifying a region of a texture used in the blit operation.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BlitGPUTexture`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some("The texture.\n"),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "mip_level",
            doc: Some("The mip level index of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "layer_or_depth_plane",
            doc: Some(
                "The layer index or depth plane of the region. This value is treated as a layer index on 2D array and cube textures, and as a depth plane on 3D textures.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "x",
            doc: Some("The left offset of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "y",
            doc: Some("The top offset of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "w",
            doc: Some("The width of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "h",
            doc: Some("The height of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUBufferLocation: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUBufferLocation",
    doc: Some(
        "A structure specifying a location in a buffer.\n\nUsed when copying data between buffers.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CopyGPUBufferToBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "buffer",
            doc: Some("The buffer.\n"),
            available_since: None,
            ty: "*mut SDL_GPUBuffer",
        },
        Field {
            name: "offset",
            doc: Some("The starting byte within the buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUBufferRegion: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUBufferRegion",
    doc: Some(
        "A structure specifying a region of a buffer.\n\nUsed when transferring data to or from buffers.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_UploadToGPUBuffer`]\n- [`SDL_DownloadFromGPUBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "buffer",
            doc: Some("The buffer.\n"),
            available_since: None,
            ty: "*mut SDL_GPUBuffer",
        },
        Field {
            name: "offset",
            doc: Some("The starting byte within the buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "size",
            doc: Some("The size in bytes of the region.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUIndirectDrawCommand: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUIndirectDrawCommand",
    doc: Some(
        "A structure specifying the parameters of an indirect draw command.\n\nNote that the `first_vertex` and `first_instance` parameters are NOT\ncompatible with built-in vertex/instance ID variables in shaders (for\nexample, SV_VertexID); GPU APIs and shader languages do not define these\nbuilt-in variables consistently, so if your shader depends on them, the\nonly way to keep behavior consistent and portable is to always pass 0 for\nthe correlating parameter in the draw calls.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_DrawGPUPrimitivesIndirect`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "num_vertices",
            doc: Some("The number of vertices to draw.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_instances",
            doc: Some("The number of instances to draw.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "first_vertex",
            doc: Some("The index of the first vertex to draw.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "first_instance",
            doc: Some("The ID of the first instance to draw.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUIndexedIndirectDrawCommand: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUIndexedIndirectDrawCommand",
    doc: Some(
        "A structure specifying the parameters of an indexed indirect draw command.\n\nNote that the `first_vertex` and `first_instance` parameters are NOT\ncompatible with built-in vertex/instance ID variables in shaders (for\nexample, SV_VertexID); GPU APIs and shader languages do not define these\nbuilt-in variables consistently, so if your shader depends on them, the\nonly way to keep behavior consistent and portable is to always pass 0 for\nthe correlating parameter in the draw calls.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_DrawGPUIndexedPrimitivesIndirect`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "num_indices",
            doc: Some("The number of indices to draw per instance.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_instances",
            doc: Some("The number of instances to draw.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "first_index",
            doc: Some("The base index within the index buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "vertex_offset",
            doc: Some(
                "The value added to the vertex index before indexing into the vertex buffer.\n",
            ),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "first_instance",
            doc: Some("The ID of the first instance to draw.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUIndirectDispatchCommand: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUIndirectDispatchCommand",
    doc: Some(
        "A structure specifying the parameters of an indexed dispatch command.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_DispatchGPUComputeIndirect`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "groupcount_x",
            doc: Some("The number of local workgroups to dispatch in the X dimension.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "groupcount_y",
            doc: Some("The number of local workgroups to dispatch in the Y dimension.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "groupcount_z",
            doc: Some("The number of local workgroups to dispatch in the Z dimension.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUSamplerCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUSamplerCreateInfo",
    doc: Some(
        "A structure specifying the parameters of a sampler.\n\nNote that mip_lod_bias is a no-op for the Metal driver. For Metal, LOD bias\nmust be applied via shader instead.\n\n## Availability\nThis function is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUSampler`]\n- [`SDL_GPUFilter`]\n- [`SDL_GPUSamplerMipmapMode`]\n- [`SDL_GPUSamplerAddressMode`]\n- [`SDL_GPUCompareOp`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "min_filter",
            doc: Some("The minification filter to apply to lookups.\n"),
            available_since: None,
            ty: "SDL_GPUFilter",
        },
        Field {
            name: "mag_filter",
            doc: Some("The magnification filter to apply to lookups.\n"),
            available_since: None,
            ty: "SDL_GPUFilter",
        },
        Field {
            name: "mipmap_mode",
            doc: Some("The mipmap filter to apply to lookups.\n"),
            available_since: None,
            ty: "SDL_GPUSamplerMipmapMode",
        },
        Field {
            name: "address_mode_u",
            doc: Some("The addressing mode for U coordinates outside [0, 1).\n"),
            available_since: None,
            ty: "SDL_GPUSamplerAddressMode",
        },
        Field {
            name: "address_mode_v",
            doc: Some("The addressing mode for V coordinates outside [0, 1).\n"),
            available_since: None,
            ty: "SDL_GPUSamplerAddressMode",
        },
        Field {
            name: "address_mode_w",
            doc: Some("The addressing mode for W coordinates outside [0, 1).\n"),
            available_since: None,
            ty: "SDL_GPUSamplerAddressMode",
        },
        Field {
            name: "mip_lod_bias",
            doc: Some("The bias to be added to mipmap LOD calculation.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "max_anisotropy",
            doc: Some(
                "The anisotropy value clamp used by the sampler. If enable_anisotropy is false, this is ignored.\n",
            ),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "compare_op",
            doc: Some("The comparison operator to apply to fetched data before filtering.\n"),
            available_since: None,
            ty: "SDL_GPUCompareOp",
        },
        Field {
            name: "min_lod",
            doc: Some("Clamps the minimum of the computed LOD value.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "max_lod",
            doc: Some("Clamps the maximum of the computed LOD value.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "enable_anisotropy",
            doc: Some("true to enable anisotropic filtering.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "enable_compare",
            doc: Some("true to enable comparison against a reference value during lookups.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "padding1",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "padding2",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "props",
            doc: Some("A properties ID for extensions. Should be 0 if no extensions are needed.\n"),
            available_since: None,
            ty: "SDL_PropertiesID",
        },
    ],
};
pub const METADATA_SDL_GPUVertexBufferDescription: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUVertexBufferDescription",
    doc: Some(
        "A structure specifying the parameters of vertex buffers used in a graphics\npipeline.\n\nWhen you call [`SDL_BindGPUVertexBuffers`], you specify the binding slots of\nthe vertex buffers. For example if you called [`SDL_BindGPUVertexBuffers`] with\na first_slot of 2 and num_bindings of 3, the binding slots 2, 3, 4 would be\nused by the vertex buffers you pass in.\n\nVertex attributes are linked to buffers via the buffer_slot field of\n[`SDL_GPUVertexAttribute`]. For example, if an attribute has a buffer_slot of\n0, then that attribute belongs to the vertex buffer bound at slot 0.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUVertexAttribute`]\n- [`SDL_GPUVertexInputRate`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "slot",
            doc: Some("The binding slot of the vertex buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "pitch",
            doc: Some("The size of a single element + the offset between elements.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "input_rate",
            doc: Some(
                "Whether attribute addressing is a function of the vertex index or instance index.\n",
            ),
            available_since: None,
            ty: "SDL_GPUVertexInputRate",
        },
        Field {
            name: "instance_step_rate",
            doc: Some("Reserved for future use. Must be set to 0.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
