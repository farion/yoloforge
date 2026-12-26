pub const METADATA_SDL_GPUVertexAttribute: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUVertexAttribute",
    doc: Some(
        "A structure specifying a vertex attribute.\n\nAll vertex attribute locations provided to an [`SDL_GPUVertexInputState`] must\nbe unique.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUVertexBufferDescription`]\n- [`SDL_GPUVertexInputState`]\n- [`SDL_GPUVertexElementFormat`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "location",
            doc: Some("The shader input location index.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "buffer_slot",
            doc: Some("The binding slot of the associated vertex buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "format",
            doc: Some("The size and type of the attribute data.\n"),
            available_since: None,
            ty: "SDL_GPUVertexElementFormat",
        },
        Field {
            name: "offset",
            doc: Some(
                "The byte offset of this attribute relative to the start of the vertex element.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUVertexInputState: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUVertexInputState",
    doc: Some(
        "A structure specifying the parameters of a graphics pipeline vertex input\nstate.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUGraphicsPipelineCreateInfo`]\n- [`SDL_GPUVertexBufferDescription`]\n- [`SDL_GPUVertexAttribute`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "vertex_buffer_descriptions",
            doc: Some("A pointer to an array of vertex buffer descriptions.\n"),
            available_since: None,
            ty: "*const SDL_GPUVertexBufferDescription",
        },
        Field {
            name: "num_vertex_buffers",
            doc: Some("The number of vertex buffer descriptions in the above array.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "vertex_attributes",
            doc: Some("A pointer to an array of vertex attribute descriptions.\n"),
            available_since: None,
            ty: "*const SDL_GPUVertexAttribute",
        },
        Field {
            name: "num_vertex_attributes",
            doc: Some("The number of vertex attribute descriptions in the above array.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUStencilOpState: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUStencilOpState",
    doc: Some(
        "A structure specifying the stencil operation state of a graphics pipeline.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUDepthStencilState`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "fail_op",
            doc: Some("The action performed on samples that fail the stencil test.\n"),
            available_since: None,
            ty: "SDL_GPUStencilOp",
        },
        Field {
            name: "pass_op",
            doc: Some("The action performed on samples that pass the depth and stencil tests.\n"),
            available_since: None,
            ty: "SDL_GPUStencilOp",
        },
        Field {
            name: "depth_fail_op",
            doc: Some(
                "The action performed on samples that pass the stencil test and fail the depth test.\n",
            ),
            available_since: None,
            ty: "SDL_GPUStencilOp",
        },
        Field {
            name: "compare_op",
            doc: Some("The comparison operator used in the stencil test.\n"),
            available_since: None,
            ty: "SDL_GPUCompareOp",
        },
    ],
};
pub const METADATA_SDL_GPUColorTargetBlendState: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUColorTargetBlendState",
    doc: Some(
        "A structure specifying the blend state of a color target.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUColorTargetDescription`]\n- [`SDL_GPUBlendFactor`]\n- [`SDL_GPUBlendOp`]\n- [`SDL_GPUColorComponentFlags`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "src_color_blendfactor",
            doc: Some("The value to be multiplied by the source RGB value.\n"),
            available_since: None,
            ty: "SDL_GPUBlendFactor",
        },
        Field {
            name: "dst_color_blendfactor",
            doc: Some("The value to be multiplied by the destination RGB value.\n"),
            available_since: None,
            ty: "SDL_GPUBlendFactor",
        },
        Field {
            name: "color_blend_op",
            doc: Some("The blend operation for the RGB components.\n"),
            available_since: None,
            ty: "SDL_GPUBlendOp",
        },
        Field {
            name: "src_alpha_blendfactor",
            doc: Some("The value to be multiplied by the source alpha.\n"),
            available_since: None,
            ty: "SDL_GPUBlendFactor",
        },
        Field {
            name: "dst_alpha_blendfactor",
            doc: Some("The value to be multiplied by the destination alpha.\n"),
            available_since: None,
            ty: "SDL_GPUBlendFactor",
        },
        Field {
            name: "alpha_blend_op",
            doc: Some("The blend operation for the alpha component.\n"),
            available_since: None,
            ty: "SDL_GPUBlendOp",
        },
        Field {
            name: "color_write_mask",
            doc: Some(
                "A bitmask specifying which of the RGBA components are enabled for writing. Writes to all channels if enable_color_write_mask is false.\n",
            ),
            available_since: None,
            ty: "SDL_GPUColorComponentFlags",
        },
        Field {
            name: "enable_blend",
            doc: Some("Whether blending is enabled for the color target.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "enable_color_write_mask",
            doc: Some("Whether the color write mask is enabled.\n"),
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
    ],
};
pub const METADATA_SDL_GPUShaderCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUShaderCreateInfo",
    doc: Some(
        "A structure specifying code and metadata for creating a shader object.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUShader`]\n- [`SDL_GPUShaderFormat`]\n- [`SDL_GPUShaderStage`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "code_size",
            doc: Some("The size in bytes of the code pointed to.\n"),
            available_since: None,
            ty: "::core::primitive::usize",
        },
        Field {
            name: "code",
            doc: Some("A pointer to shader code.\n"),
            available_since: None,
            ty: "*const Uint8",
        },
        Field {
            name: "entrypoint",
            doc: Some(
                "A pointer to a null-terminated UTF-8 string specifying the entry point function name for the shader.\n",
            ),
            available_since: None,
            ty: "*const ::core::ffi::c_char",
        },
        Field {
            name: "format",
            doc: Some("The format of the shader code.\n"),
            available_since: None,
            ty: "SDL_GPUShaderFormat",
        },
        Field {
            name: "stage",
            doc: Some("The stage the shader program corresponds to.\n"),
            available_since: None,
            ty: "SDL_GPUShaderStage",
        },
        Field {
            name: "num_samplers",
            doc: Some("The number of samplers defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_storage_textures",
            doc: Some("The number of storage textures defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_storage_buffers",
            doc: Some("The number of storage buffers defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_uniform_buffers",
            doc: Some("The number of uniform buffers defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "props",
            doc: Some("A properties ID for extensions. Should be 0 if no extensions are needed.\n"),
            available_since: None,
            ty: "SDL_PropertiesID",
        },
    ],
};
pub const METADATA_SDL_GPUTextureCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTextureCreateInfo",
    doc: Some(
        "A structure specifying the parameters of a texture.\n\nUsage flags can be bitwise OR'd together for combinations of usages. Note\nthat certain usage combinations are invalid, for example SAMPLER and\nGRAPHICS_STORAGE.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUTexture`]\n- [`SDL_GPUTextureType`]\n- [`SDL_GPUTextureFormat`]\n- [`SDL_GPUTextureUsageFlags`]\n- [`SDL_GPUSampleCount`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("The base dimensionality of the texture.\n"),
            available_since: None,
            ty: "SDL_GPUTextureType",
        },
        Field {
            name: "format",
            doc: Some("The pixel format of the texture.\n"),
            available_since: None,
            ty: "SDL_GPUTextureFormat",
        },
        Field {
            name: "usage",
            doc: Some("How the texture is intended to be used by the client.\n"),
            available_since: None,
            ty: "SDL_GPUTextureUsageFlags",
        },
        Field {
            name: "width",
            doc: Some("The width of the texture.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "height",
            doc: Some("The height of the texture.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "layer_count_or_depth",
            doc: Some(
                "The layer count or depth of the texture. This value is treated as a layer count on 2D array textures, and as a depth value on 3D textures.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_levels",
            doc: Some("The number of mip levels in the texture.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "sample_count",
            doc: Some(
                "The number of samples per texel. Only applies if the texture is used as a render target.\n",
            ),
            available_since: None,
            ty: "SDL_GPUSampleCount",
        },
        Field {
            name: "props",
            doc: Some("A properties ID for extensions. Should be 0 if no extensions are needed.\n"),
            available_since: None,
            ty: "SDL_PropertiesID",
        },
    ],
};
pub const METADATA_SDL_GPUBufferCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUBufferCreateInfo",
    doc: Some(
        "A structure specifying the parameters of a buffer.\n\nUsage flags can be bitwise OR'd together for combinations of usages. Note\nthat certain combinations are invalid, for example VERTEX and INDEX.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUBuffer`]\n- [`SDL_GPUBufferUsageFlags`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "usage",
            doc: Some("How the buffer is intended to be used by the client.\n"),
            available_since: None,
            ty: "SDL_GPUBufferUsageFlags",
        },
        Field {
            name: "size",
            doc: Some("The size in bytes of the buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "props",
            doc: Some("A properties ID for extensions. Should be 0 if no extensions are needed.\n"),
            available_since: None,
            ty: "SDL_PropertiesID",
        },
    ],
};
pub const METADATA_SDL_GPUTransferBufferCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTransferBufferCreateInfo",
    doc: Some(
        "A structure specifying the parameters of a transfer buffer.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUTransferBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "usage",
            doc: Some("How the transfer buffer is intended to be used by the client.\n"),
            available_since: None,
            ty: "SDL_GPUTransferBufferUsage",
        },
        Field {
            name: "size",
            doc: Some("The size in bytes of the transfer buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "props",
            doc: Some("A properties ID for extensions. Should be 0 if no extensions are needed.\n"),
            available_since: None,
            ty: "SDL_PropertiesID",
        },
    ],
};
pub const METADATA_SDL_GPURasterizerState: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPURasterizerState",
    doc: Some(
        "A structure specifying the parameters of the graphics pipeline rasterizer\nstate.\n\nNote that [`SDL_GPU_FILLMODE_LINE`] is not supported on many Android devices.\nFor those devices, the fill mode will automatically fall back to FILL.\n\nAlso note that the D3D12 driver will enable depth clamping even if\nenable_depth_clip is true. If you need this clamp+clip behavior, consider\nenabling depth clip and then manually clamping depth in your fragment\nshaders on Metal and Vulkan.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUGraphicsPipelineCreateInfo`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "fill_mode",
            doc: Some("Whether polygons will be filled in or drawn as lines.\n"),
            available_since: None,
            ty: "SDL_GPUFillMode",
        },
        Field {
            name: "cull_mode",
            doc: Some("The facing direction in which triangles will be culled.\n"),
            available_since: None,
            ty: "SDL_GPUCullMode",
        },
        Field {
            name: "front_face",
            doc: Some(
                "The vertex winding that will cause a triangle to be determined as front-facing.\n",
            ),
            available_since: None,
            ty: "SDL_GPUFrontFace",
        },
        Field {
            name: "depth_bias_constant_factor",
            doc: Some("A scalar factor controlling the depth value added to each fragment.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "depth_bias_clamp",
            doc: Some("The maximum depth bias of a fragment.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "depth_bias_slope_factor",
            doc: Some("A scalar factor applied to a fragment's slope in depth calculations.\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "enable_depth_bias",
            doc: Some("true to bias fragment depth values.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "enable_depth_clip",
            doc: Some("true to enable depth clip, false to enable depth clamp.\n"),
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
    ],
};
pub const METADATA_SDL_GPUMultisampleState: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUMultisampleState",
    doc: Some(
        "A structure specifying the parameters of the graphics pipeline multisample\nstate.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUGraphicsPipelineCreateInfo`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "sample_count",
            doc: Some("The number of samples to be used in rasterization.\n"),
            available_since: None,
            ty: "SDL_GPUSampleCount",
        },
        Field {
            name: "sample_mask",
            doc: Some("Reserved for future use. Must be set to 0.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "enable_mask",
            doc: Some("Reserved for future use. Must be set to false.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "enable_alpha_to_coverage",
            doc: Some("true enables the alpha-to-coverage feature.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "padding2",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "padding3",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
    ],
};
pub const METADATA_SDL_GPUDepthStencilState: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUDepthStencilState",
    doc: Some(
        "A structure specifying the parameters of the graphics pipeline depth\nstencil state.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUGraphicsPipelineCreateInfo`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "compare_op",
            doc: Some("The comparison operator used for depth testing.\n"),
            available_since: None,
            ty: "SDL_GPUCompareOp",
        },
        Field {
            name: "back_stencil_state",
            doc: Some("The stencil op state for back-facing triangles.\n"),
            available_since: None,
            ty: "SDL_GPUStencilOpState",
        },
        Field {
            name: "front_stencil_state",
            doc: Some("The stencil op state for front-facing triangles.\n"),
            available_since: None,
            ty: "SDL_GPUStencilOpState",
        },
        Field {
            name: "compare_mask",
            doc: Some(
                "Selects the bits of the stencil values participating in the stencil test.\n",
            ),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "write_mask",
            doc: Some("Selects the bits of the stencil values updated by the stencil test.\n"),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "enable_depth_test",
            doc: Some("true enables the depth test.\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "enable_depth_write",
            doc: Some(
                "true enables depth writes. Depth writes are always disabled when enable_depth_test is false.\n",
            ),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "enable_stencil_test",
            doc: Some("true enables the stencil test.\n"),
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
            name: "padding3",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
    ],
};
pub const METADATA_SDL_GPUColorTargetDescription: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUColorTargetDescription",
    doc: Some(
        "A structure specifying the parameters of color targets used in a graphics\npipeline.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUGraphicsPipelineTargetInfo`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "format",
            doc: Some("The pixel format of the texture to be used as a color target.\n"),
            available_since: None,
            ty: "SDL_GPUTextureFormat",
        },
        Field {
            name: "blend_state",
            doc: Some("The blend state to be used for the color target.\n"),
            available_since: None,
            ty: "SDL_GPUColorTargetBlendState",
        },
    ],
};
pub const METADATA_SDL_GPUGraphicsPipelineTargetInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUGraphicsPipelineTargetInfo",
    doc: Some(
        "A structure specifying the descriptions of render targets used in a\ngraphics pipeline.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GPUGraphicsPipelineCreateInfo`]\n- [`SDL_GPUColorTargetDescription`]\n- [`SDL_GPUTextureFormat`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "color_target_descriptions",
            doc: Some("A pointer to an array of color target descriptions.\n"),
            available_since: None,
            ty: "*const SDL_GPUColorTargetDescription",
        },
        Field {
            name: "num_color_targets",
            doc: Some("The number of color target descriptions in the above array.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "depth_stencil_format",
            doc: Some(
                "The pixel format of the depth-stencil target. Ignored if has_depth_stencil_target is false.\n",
            ),
            available_since: None,
            ty: "SDL_GPUTextureFormat",
        },
        Field {
            name: "has_depth_stencil_target",
            doc: Some("true specifies that the pipeline uses a depth-stencil target.\n"),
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
            name: "padding3",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
    ],
};
pub const METADATA_SDL_GPUGraphicsPipelineCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUGraphicsPipelineCreateInfo",
    doc: Some(
        "A structure specifying the parameters of a graphics pipeline state.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n- [`SDL_GPUShader`]\n- [`SDL_GPUVertexInputState`]\n- [`SDL_GPUPrimitiveType`]\n- [`SDL_GPURasterizerState`]\n- [`SDL_GPUMultisampleState`]\n- [`SDL_GPUDepthStencilState`]\n- [`SDL_GPUGraphicsPipelineTargetInfo`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "vertex_shader",
            doc: Some("The vertex shader used by the graphics pipeline.\n"),
            available_since: None,
            ty: "*mut SDL_GPUShader",
        },
        Field {
            name: "fragment_shader",
            doc: Some("The fragment shader used by the graphics pipeline.\n"),
            available_since: None,
            ty: "*mut SDL_GPUShader",
        },
        Field {
            name: "vertex_input_state",
            doc: Some("The vertex layout of the graphics pipeline.\n"),
            available_since: None,
            ty: "SDL_GPUVertexInputState",
        },
        Field {
            name: "primitive_type",
            doc: Some("The primitive topology of the graphics pipeline.\n"),
            available_since: None,
            ty: "SDL_GPUPrimitiveType",
        },
        Field {
            name: "rasterizer_state",
            doc: Some("The rasterizer state of the graphics pipeline.\n"),
            available_since: None,
            ty: "SDL_GPURasterizerState",
        },
        Field {
            name: "multisample_state",
            doc: Some("The multisample state of the graphics pipeline.\n"),
            available_since: None,
            ty: "SDL_GPUMultisampleState",
        },
        Field {
            name: "depth_stencil_state",
            doc: Some("The depth-stencil state of the graphics pipeline.\n"),
            available_since: None,
            ty: "SDL_GPUDepthStencilState",
        },
        Field {
            name: "target_info",
            doc: Some("Formats and blend modes for the render targets of the graphics pipeline.\n"),
            available_since: None,
            ty: "SDL_GPUGraphicsPipelineTargetInfo",
        },
        Field {
            name: "props",
            doc: Some("A properties ID for extensions. Should be 0 if no extensions are needed.\n"),
            available_since: None,
            ty: "SDL_PropertiesID",
        },
    ],
};
