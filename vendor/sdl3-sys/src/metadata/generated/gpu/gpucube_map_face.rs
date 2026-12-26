pub const METADATA_SDL_GPUCubeMapFace: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUCubeMapFace",
    short_name: "GPUCubeMapFace",
    doc: Some(
        "Specifies the face of a cube map.\n\nCan be passed in as the layer field in texture-related structs.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_CUBEMAPFACE_POSITIVEX",
            short_name: "POSITIVEX",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CUBEMAPFACE_NEGATIVEX",
            short_name: "NEGATIVEX",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CUBEMAPFACE_POSITIVEY",
            short_name: "POSITIVEY",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CUBEMAPFACE_NEGATIVEY",
            short_name: "NEGATIVEY",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CUBEMAPFACE_POSITIVEZ",
            short_name: "POSITIVEZ",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CUBEMAPFACE_NEGATIVEZ",
            short_name: "NEGATIVEZ",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUBufferUsageFlags: Group = Group {
    module: "gpu",
    kind: GroupKind::Flags,
    name: "SDL_GPUBufferUsageFlags",
    short_name: "GPUBufferUsageFlags",
    doc: Some(
        "Specifies how a buffer is intended to be used by the client.\n\nA buffer must have at least one usage flag.\n\nIf a buffer has multiple read usages, this may lead to a performance penalty\ndue to more conservative memory barriers, but it also may not necessarily affect the performance.\n\nUnlike textures, READ | WRITE can be used for simultaneous read-write\nusage. The same data synchronization concerns as textures apply.\n\nIf you use a STORAGE flag, the data in the buffer must respect std140\nlayout conventions. In practical terms this means you must ensure that vec3\nand vec4 fields are 16-byte aligned.\n\n## Availability\nThis datatype is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_BUFFERUSAGE_VERTEX",
            short_name: "VERTEX",
            doc: Some("Buffer is a vertex buffer.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BUFFERUSAGE_INDEX",
            short_name: "INDEX",
            doc: Some("Buffer is an index buffer.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BUFFERUSAGE_INDIRECT",
            short_name: "INDIRECT",
            doc: Some("Buffer is an indirect buffer.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ",
            short_name: "GRAPHICS_STORAGE_READ",
            doc: Some("Buffer supports storage reads in graphics stages.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ",
            short_name: "COMPUTE_STORAGE_READ",
            doc: Some("Buffer supports storage reads in the compute stage.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE",
            short_name: "COMPUTE_STORAGE_WRITE",
            doc: Some("Buffer supports storage writes in the compute stage.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUTransferBufferUsage: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUTransferBufferUsage",
    short_name: "GPUTransferBufferUsage",
    doc: Some(
        "Specifies how a transfer buffer is intended to be used by the client.\n\nNote that mapping and copying FROM an upload transfer buffer or TO a\ndownload transfer buffer is undefined behavior.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUTransferBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD",
            short_name: "UPLOAD",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD",
            short_name: "DOWNLOAD",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUShaderStage: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUShaderStage",
    short_name: "GPUShaderStage",
    doc: Some(
        "Specifies which stage a shader program corresponds to.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUShader`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_SHADERSTAGE_VERTEX",
            short_name: "VERTEX",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERSTAGE_FRAGMENT",
            short_name: "FRAGMENT",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUShaderFormat: Group = Group {
    module: "gpu",
    kind: GroupKind::Flags,
    name: "SDL_GPUShaderFormat",
    short_name: "GPUShaderFormat",
    doc: Some(
        "Specifies the format of shader code.\n\nEach format corresponds to a specific backend that accepts it.\n\n## Availability\nThis datatype is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUShader`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_INVALID",
            short_name: "INVALID",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_PRIVATE",
            short_name: "PRIVATE",
            doc: Some("Shaders for NDA'd platforms.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_SPIRV",
            short_name: "SPIRV",
            doc: Some("SPIR-V shaders for Vulkan.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_DXBC",
            short_name: "DXBC",
            doc: Some("DXBC SM5_1 shaders for D3D12.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_DXIL",
            short_name: "DXIL",
            doc: Some("DXIL SM6_0 shaders for D3D12.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_MSL",
            short_name: "MSL",
            doc: Some("MSL shaders for Metal.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_SHADERFORMAT_METALLIB",
            short_name: "METALLIB",
            doc: Some("Precompiled metallib shaders for Metal.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUVertexElementFormat: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUVertexElementFormat",
    short_name: "GPUVertexElementFormat",
    doc: Some(
        "Specifies the format of a vertex attribute.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_INVALID",
            short_name: "INVALID",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_INT",
            short_name: "INT",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_INT2",
            short_name: "INT2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_INT3",
            short_name: "INT3",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_INT4",
            short_name: "INT4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UINT",
            short_name: "UINT",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UINT2",
            short_name: "UINT2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UINT3",
            short_name: "UINT3",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UINT4",
            short_name: "UINT4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_FLOAT",
            short_name: "FLOAT",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_FLOAT2",
            short_name: "FLOAT2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_FLOAT3",
            short_name: "FLOAT3",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4",
            short_name: "FLOAT4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_BYTE2",
            short_name: "BYTE2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_BYTE4",
            short_name: "BYTE4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UBYTE2",
            short_name: "UBYTE2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UBYTE4",
            short_name: "UBYTE4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_BYTE2_NORM",
            short_name: "BYTE2_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_BYTE4_NORM",
            short_name: "BYTE4_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UBYTE2_NORM",
            short_name: "UBYTE2_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_UBYTE4_NORM",
            short_name: "UBYTE4_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_SHORT2",
            short_name: "SHORT2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_SHORT4",
            short_name: "SHORT4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_USHORT2",
            short_name: "USHORT2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_USHORT4",
            short_name: "USHORT4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_SHORT2_NORM",
            short_name: "SHORT2_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_SHORT4_NORM",
            short_name: "SHORT4_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_USHORT2_NORM",
            short_name: "USHORT2_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_USHORT4_NORM",
            short_name: "USHORT4_NORM",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_HALF2",
            short_name: "HALF2",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXELEMENTFORMAT_HALF4",
            short_name: "HALF4",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUVertexInputRate: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUVertexInputRate",
    short_name: "GPUVertexInputRate",
    doc: Some(
        "Specifies the rate at which vertex attributes are pulled from buffers.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_VERTEXINPUTRATE_VERTEX",
            short_name: "VERTEX",
            doc: Some("Attribute addressing is a function of the vertex index.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_VERTEXINPUTRATE_INSTANCE",
            short_name: "INSTANCE",
            doc: Some("Attribute addressing is a function of the instance index.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUFillMode: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUFillMode",
    short_name: "GPUFillMode",
    doc: Some(
        "Specifies the fill mode of the graphics pipeline.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_FILLMODE_FILL",
            short_name: "FILL",
            doc: Some("Polygons will be rendered via rasterization.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_FILLMODE_LINE",
            short_name: "LINE",
            doc: Some("Polygon edges will be drawn as line segments.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUCullMode: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUCullMode",
    short_name: "GPUCullMode",
    doc: Some(
        "Specifies the facing direction in which triangle faces will be culled.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_CULLMODE_NONE",
            short_name: "NONE",
            doc: Some("No triangles are culled.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CULLMODE_FRONT",
            short_name: "FRONT",
            doc: Some("Front-facing triangles are culled.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_CULLMODE_BACK",
            short_name: "BACK",
            doc: Some("Back-facing triangles are culled.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUFrontFace: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUFrontFace",
    short_name: "GPUFrontFace",
    doc: Some(
        "Specifies the vertex winding that will cause a triangle to be determined to\nbe front-facing.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_FRONTFACE_COUNTER_CLOCKWISE",
            short_name: "COUNTER_CLOCKWISE",
            doc: Some(
                "A triangle with counter-clockwise vertex winding will be considered front-facing.\n",
            ),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_FRONTFACE_CLOCKWISE",
            short_name: "CLOCKWISE",
            doc: Some(
                "A triangle with clockwise vertex winding will be considered front-facing.\n",
            ),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUCompareOp: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUCompareOp",
    short_name: "GPUCompareOp",
    doc: Some(
        "Specifies a comparison operator for depth, stencil and sampler operations.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_COMPAREOP_INVALID",
            short_name: "INVALID",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_NEVER",
            short_name: "NEVER",
            doc: Some("The comparison always evaluates false.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_LESS",
            short_name: "LESS",
            doc: Some("The comparison evaluates reference < test.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_EQUAL",
            short_name: "EQUAL",
            doc: Some("The comparison evaluates reference == test.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_LESS_OR_EQUAL",
            short_name: "LESS_OR_EQUAL",
            doc: Some("The comparison evaluates reference <= test.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_GREATER",
            short_name: "GREATER",
            doc: Some("The comparison evaluates reference > test.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_NOT_EQUAL",
            short_name: "NOT_EQUAL",
            doc: Some("The comparison evaluates reference != test.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_GREATER_OR_EQUAL",
            short_name: "GREATER_OR_EQUAL",
            doc: Some("The comparison evaluates reference >= test.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_COMPAREOP_ALWAYS",
            short_name: "ALWAYS",
            doc: Some("The comparison always evaluates true.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUStencilOp: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUStencilOp",
    short_name: "GPUStencilOp",
    doc: Some(
        "Specifies what happens to a stored stencil value if stencil tests fail or\npass.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_STENCILOP_INVALID",
            short_name: "INVALID",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_KEEP",
            short_name: "KEEP",
            doc: Some("Keeps the current value.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_ZERO",
            short_name: "ZERO",
            doc: Some("Sets the value to 0.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_REPLACE",
            short_name: "REPLACE",
            doc: Some("Sets the value to reference.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_INCREMENT_AND_CLAMP",
            short_name: "INCREMENT_AND_CLAMP",
            doc: Some("Increments the current value and clamps to the maximum value.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_DECREMENT_AND_CLAMP",
            short_name: "DECREMENT_AND_CLAMP",
            doc: Some("Decrements the current value and clamps to 0.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_INVERT",
            short_name: "INVERT",
            doc: Some("Bitwise-inverts the current value.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_INCREMENT_AND_WRAP",
            short_name: "INCREMENT_AND_WRAP",
            doc: Some("Increments the current value and wraps back to 0.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_STENCILOP_DECREMENT_AND_WRAP",
            short_name: "DECREMENT_AND_WRAP",
            doc: Some("Decrements the current value and wraps to the maximum value.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUBlendOp: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUBlendOp",
    short_name: "GPUBlendOp",
    doc: Some(
        "Specifies the operator to be used when pixels in a render target are\nblended with existing pixels in the texture.\n\nThe source color is the value written by the fragment shader. The\ndestination color is the value currently existing in the texture.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_BLENDOP_INVALID",
            short_name: "INVALID",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDOP_ADD",
            short_name: "ADD",
            doc: Some("(source * source_factor) + (destination * destination_factor)\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDOP_SUBTRACT",
            short_name: "SUBTRACT",
            doc: Some("(source * source_factor) - (destination * destination_factor)\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDOP_REVERSE_SUBTRACT",
            short_name: "REVERSE_SUBTRACT",
            doc: Some("(destination * destination_factor) - (source * source_factor)\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDOP_MIN",
            short_name: "MIN",
            doc: Some("min(source, destination)\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDOP_MAX",
            short_name: "MAX",
            doc: Some("max(source, destination)\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_GPUBlendFactor: Group = Group {
    module: "gpu",
    kind: GroupKind::Enum,
    name: "SDL_GPUBlendFactor",
    short_name: "GPUBlendFactor",
    doc: Some(
        "Specifies a blending factor to be used when pixels in a render target are\nblended with existing pixels in the texture.\n\nThe source color is the value written by the fragment shader. The\ndestination color is the value currently existing in the texture.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUGraphicsPipeline`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_INVALID",
            short_name: "INVALID",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ZERO",
            short_name: "ZERO",
            doc: Some("0\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ONE",
            short_name: "ONE",
            doc: Some("1\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_SRC_COLOR",
            short_name: "SRC_COLOR",
            doc: Some("source color\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_COLOR",
            short_name: "ONE_MINUS_SRC_COLOR",
            doc: Some("1 - source color\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_DST_COLOR",
            short_name: "DST_COLOR",
            doc: Some("destination color\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ONE_MINUS_DST_COLOR",
            short_name: "ONE_MINUS_DST_COLOR",
            doc: Some("1 - destination color\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_SRC_ALPHA",
            short_name: "SRC_ALPHA",
            doc: Some("source alpha\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA",
            short_name: "ONE_MINUS_SRC_ALPHA",
            doc: Some("1 - source alpha\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_DST_ALPHA",
            short_name: "DST_ALPHA",
            doc: Some("destination alpha\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ONE_MINUS_DST_ALPHA",
            short_name: "ONE_MINUS_DST_ALPHA",
            doc: Some("1 - destination alpha\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_CONSTANT_COLOR",
            short_name: "CONSTANT_COLOR",
            doc: Some("blend constant\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_ONE_MINUS_CONSTANT_COLOR",
            short_name: "ONE_MINUS_CONSTANT_COLOR",
            doc: Some("1 - blend constant\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GPU_BLENDFACTOR_SRC_ALPHA_SATURATE",
            short_name: "SRC_ALPHA_SATURATE",
            doc: Some("min(source alpha, 1 - destination alpha)\n"),
            available_since: None,
        },
    ],
};
