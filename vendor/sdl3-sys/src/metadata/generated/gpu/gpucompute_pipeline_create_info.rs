pub const METADATA_SDL_GPUComputePipelineCreateInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUComputePipelineCreateInfo",
    doc: Some(
        "A structure specifying the parameters of a compute pipeline state.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_CreateGPUComputePipeline`]\n- [`SDL_GPUShaderFormat`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "code_size",
            doc: Some("The size in bytes of the compute shader code pointed to.\n"),
            available_since: None,
            ty: "::core::primitive::usize",
        },
        Field {
            name: "code",
            doc: Some("A pointer to compute shader code.\n"),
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
            doc: Some("The format of the compute shader code.\n"),
            available_since: None,
            ty: "SDL_GPUShaderFormat",
        },
        Field {
            name: "num_samplers",
            doc: Some("The number of samplers defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_readonly_storage_textures",
            doc: Some("The number of readonly storage textures defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_readonly_storage_buffers",
            doc: Some("The number of readonly storage buffers defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_readwrite_storage_textures",
            doc: Some("The number of read-write storage textures defined in the shader.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "num_readwrite_storage_buffers",
            doc: Some("The number of read-write storage buffers defined in the shader.\n"),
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
            name: "threadcount_x",
            doc: Some(
                "The number of threads in the X dimension. This should match the value in the shader.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "threadcount_y",
            doc: Some(
                "The number of threads in the Y dimension. This should match the value in the shader.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "threadcount_z",
            doc: Some(
                "The number of threads in the Z dimension. This should match the value in the shader.\n",
            ),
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
pub const METADATA_SDL_GPUColorTargetInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUColorTargetInfo",
    doc: Some(
        "A structure specifying the parameters of a color target used by a render\npass.\n\nThe load_op field determines what is done with the texture at the beginning\nof the render pass.\n\n- LOAD: Loads the data currently in the texture. Not recommended for\nmultisample textures as it requires significant memory bandwidth.\n- CLEAR: Clears the texture to a single color.\n- DONT_CARE: The driver will do whatever it wants with the texture memory.\nThis is a good option if you know that every single pixel will be touched\nin the render pass.\n\nThe store_op field determines what is done with the color results of the\nrender pass.\n\n- STORE: Stores the results of the render pass in the texture. Not\nrecommended for multisample textures as it requires significant memory\nbandwidth.\n- DONT_CARE: The driver will do whatever it wants with the texture memory.\nThis is often a good option for depth/stencil textures.\n- RESOLVE: Resolves a multisample texture into resolve_texture, which must\nhave a sample count of 1. Then the driver may discard the multisample\ntexture memory. This is the most performant method of resolving a\nmultisample target.\n- RESOLVE_AND_STORE: Resolves a multisample texture into the\nresolve_texture, which must have a sample count of 1. Then the driver\nstores the multisample texture's contents. Not recommended as it requires\nsignificant memory bandwidth.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BeginGPURenderPass`]\n- [`SDL_FColor`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some("The texture that will be used as a color target by a render pass.\n"),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "mip_level",
            doc: Some("The mip level to use as a color target.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "layer_or_depth_plane",
            doc: Some(
                "The layer index or depth plane to use as a color target. This value is treated as a layer index on 2D array and cube textures, and as a depth plane on 3D textures.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "clear_color",
            doc: Some(
                "The color to clear the color target to at the start of the render pass. Ignored if [`SDL_GPU_LOADOP_CLEAR`] is not used.\n",
            ),
            available_since: None,
            ty: "SDL_FColor",
        },
        Field {
            name: "load_op",
            doc: Some(
                "What is done with the contents of the color target at the beginning of the render pass.\n",
            ),
            available_since: None,
            ty: "SDL_GPULoadOp",
        },
        Field {
            name: "store_op",
            doc: Some("What is done with the results of the render pass.\n"),
            available_since: None,
            ty: "SDL_GPUStoreOp",
        },
        Field {
            name: "resolve_texture",
            doc: Some(
                "The texture that will receive the results of a multisample resolve operation. Ignored if a RESOLVE* store_op is not used.\n",
            ),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "resolve_mip_level",
            doc: Some(
                "The mip level of the resolve texture to use for the resolve operation. Ignored if a RESOLVE* store_op is not used.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "resolve_layer",
            doc: Some(
                "The layer index of the resolve texture to use for the resolve operation. Ignored if a RESOLVE* store_op is not used.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "cycle",
            doc: Some("true cycles the texture if the texture is bound and load_op is not LOAD\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "cycle_resolve_texture",
            doc: Some(
                "true cycles the resolve texture if the resolve texture is bound. Ignored if a RESOLVE* store_op is not used.\n",
            ),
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
pub const METADATA_SDL_GPUDepthStencilTargetInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUDepthStencilTargetInfo",
    doc: Some(
        "A structure specifying the parameters of a depth-stencil target used by a\nrender pass.\n\nThe load_op field determines what is done with the depth contents of the\ntexture at the beginning of the render pass.\n\n- LOAD: Loads the depth values currently in the texture.\n- CLEAR: Clears the texture to a single depth.\n- DONT_CARE: The driver will do whatever it wants with the memory. This is\na good option if you know that every single pixel will be touched in the\nrender pass.\n\nThe store_op field determines what is done with the depth results of the\nrender pass.\n\n- STORE: Stores the depth results in the texture.\n- DONT_CARE: The driver will do whatever it wants with the depth results.\nThis is often a good option for depth/stencil textures that don't need to\nbe reused again.\n\nThe stencil_load_op field determines what is done with the stencil contents\nof the texture at the beginning of the render pass.\n\n- LOAD: Loads the stencil values currently in the texture.\n- CLEAR: Clears the stencil values to a single value.\n- DONT_CARE: The driver will do whatever it wants with the memory. This is\na good option if you know that every single pixel will be touched in the\nrender pass.\n\nThe stencil_store_op field determines what is done with the stencil results\nof the render pass.\n\n- STORE: Stores the stencil results in the texture.\n- DONT_CARE: The driver will do whatever it wants with the stencil results.\nThis is often a good option for depth/stencil textures that don't need to\nbe reused again.\n\nNote that depth/stencil targets do not support multisample resolves.\n\nDue to ABI limitations, depth textures with more than 255 layers are not\nsupported.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BeginGPURenderPass`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some(
                "The texture that will be used as the depth stencil target by the render pass.\n",
            ),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "clear_depth",
            doc: Some(
                "The value to clear the depth component to at the beginning of the render pass. Ignored if [`SDL_GPU_LOADOP_CLEAR`] is not used.\n",
            ),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "load_op",
            doc: Some(
                "What is done with the depth contents at the beginning of the render pass.\n",
            ),
            available_since: None,
            ty: "SDL_GPULoadOp",
        },
        Field {
            name: "store_op",
            doc: Some("What is done with the depth results of the render pass.\n"),
            available_since: None,
            ty: "SDL_GPUStoreOp",
        },
        Field {
            name: "stencil_load_op",
            doc: Some(
                "What is done with the stencil contents at the beginning of the render pass.\n",
            ),
            available_since: None,
            ty: "SDL_GPULoadOp",
        },
        Field {
            name: "stencil_store_op",
            doc: Some("What is done with the stencil results of the render pass.\n"),
            available_since: None,
            ty: "SDL_GPUStoreOp",
        },
        Field {
            name: "cycle",
            doc: Some(
                "true cycles the texture if the texture is bound and any load ops are not LOAD\n",
            ),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "clear_stencil",
            doc: Some(
                "The value to clear the stencil component to at the beginning of the render pass. Ignored if [`SDL_GPU_LOADOP_CLEAR`] is not used.\n",
            ),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "mip_level",
            doc: Some("The mip level to use as the depth stencil target.\n"),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "layer",
            doc: Some("The layer index to use as the depth stencil target.\n"),
            available_since: None,
            ty: "Uint8",
        },
    ],
};
pub const METADATA_SDL_GPUBlitInfo: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUBlitInfo",
    doc: Some(
        "A structure containing parameters for a blit command.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BlitGPUTexture`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "source",
            doc: Some("The source region for the blit.\n"),
            available_since: None,
            ty: "SDL_GPUBlitRegion",
        },
        Field {
            name: "destination",
            doc: Some("The destination region for the blit.\n"),
            available_since: None,
            ty: "SDL_GPUBlitRegion",
        },
        Field {
            name: "load_op",
            doc: Some("What is done with the contents of the destination before the blit.\n"),
            available_since: None,
            ty: "SDL_GPULoadOp",
        },
        Field {
            name: "clear_color",
            doc: Some(
                "The color to clear the destination region to before the blit. Ignored if load_op is not [`SDL_GPU_LOADOP_CLEAR`].\n",
            ),
            available_since: None,
            ty: "SDL_FColor",
        },
        Field {
            name: "flip_mode",
            doc: Some("The flip mode for the source region.\n"),
            available_since: None,
            ty: "SDL_FlipMode",
        },
        Field {
            name: "filter",
            doc: Some("The filter mode used when blitting.\n"),
            available_since: None,
            ty: "SDL_GPUFilter",
        },
        Field {
            name: "cycle",
            doc: Some("true cycles the destination texture if it is already bound.\n"),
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
pub const METADATA_SDL_GPUBufferBinding: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUBufferBinding",
    doc: Some(
        "A structure specifying parameters in a buffer binding call.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BindGPUVertexBuffers`]\n- [`SDL_BindGPUIndexBuffer`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "buffer",
            doc: Some(
                "The buffer to bind. Must have been created with [`SDL_GPU_BUFFERUSAGE_VERTEX`] for [`SDL_BindGPUVertexBuffers`], or [`SDL_GPU_BUFFERUSAGE_INDEX`] for [`SDL_BindGPUIndexBuffer`].\n",
            ),
            available_since: None,
            ty: "*mut SDL_GPUBuffer",
        },
        Field {
            name: "offset",
            doc: Some("The starting byte of the data to bind in the buffer.\n"),
            available_since: None,
            ty: "Uint32",
        },
    ],
};
pub const METADATA_SDL_GPUTextureSamplerBinding: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUTextureSamplerBinding",
    doc: Some(
        "A structure specifying parameters in a sampler binding call.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BindGPUVertexSamplers`]\n- [`SDL_BindGPUFragmentSamplers`]\n- [`SDL_GPUTexture`]\n- [`SDL_GPUSampler`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some(
                "The texture to bind. Must have been created with [`SDL_GPU_TEXTUREUSAGE_SAMPLER`].\n",
            ),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "sampler",
            doc: Some("The sampler to bind.\n"),
            available_since: None,
            ty: "*mut SDL_GPUSampler",
        },
    ],
};
pub const METADATA_SDL_GPUStorageBufferReadWriteBinding: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUStorageBufferReadWriteBinding",
    doc: Some(
        "A structure specifying parameters related to binding buffers in a compute\npass.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BeginGPUComputePass`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "buffer",
            doc: Some(
                "The buffer to bind. Must have been created with [`SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE`].\n",
            ),
            available_since: None,
            ty: "*mut SDL_GPUBuffer",
        },
        Field {
            name: "cycle",
            doc: Some("true cycles the buffer if it is already bound.\n"),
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
pub const METADATA_SDL_GPUStorageTextureReadWriteBinding: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUStorageTextureReadWriteBinding",
    doc: Some(
        "A structure specifying parameters related to binding textures in a compute\npass.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_BeginGPUComputePass`]\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "texture",
            doc: Some(
                "The texture to bind. Must have been created with [`SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_WRITE`] or [`SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE`].\n",
            ),
            available_since: None,
            ty: "*mut SDL_GPUTexture",
        },
        Field {
            name: "mip_level",
            doc: Some("The mip level index to bind.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "layer",
            doc: Some("The layer index to bind.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "cycle",
            doc: Some("true cycles the texture if it is already bound.\n"),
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
pub const METADATA_SDL_GPUVulkanOptions: Struct = Struct {
    module: "gpu",
    kind: StructKind::Struct,
    name: "SDL_GPUVulkanOptions",
    doc: Some(
        "A structure specifying additional options when using Vulkan.\n\nWhen no such structure is provided, SDL will use Vulkan API version 1.0 and\na minimal set of features. The requested API version influences how the\nfeature_list is processed by SDL. When requesting API version 1.0, the\nfeature_list is ignored. Only the vulkan_10_physical_device_features and\nthe extension lists are used. When requesting API version 1.1, the\nfeature_list is scanned for feature structures introduced in Vulkan 1.1.\nWhen requesting Vulkan 1.2 or higher, the feature_list is additionally\nscanned for compound feature structs such as\nVkPhysicalDeviceVulkan11Features. The device and instance extension lists,\nas well as vulkan_10_physical_device_features, are always processed.\n\n## Availability\nThis struct is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
    fields: &[
        Field {
            name: "vulkan_api_version",
            doc: Some(
                "The Vulkan API version to request for the instance. Use Vulkan's VK_MAKE_VERSION or VK_MAKE_API_VERSION.\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "feature_list",
            doc: Some(
                "Pointer to the first element of a chain of Vulkan feature structs. (Requires API version 1.1 or higher.)\n",
            ),
            available_since: None,
            ty: "*mut ::core::ffi::c_void",
        },
        Field {
            name: "vulkan_10_physical_device_features",
            doc: Some(
                "Pointer to a VkPhysicalDeviceFeatures struct to enable additional Vulkan 1.0 features.\n",
            ),
            available_since: None,
            ty: "*mut ::core::ffi::c_void",
        },
        Field {
            name: "device_extension_count",
            doc: Some("Number of additional device extensions to require.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "device_extension_names",
            doc: Some("Pointer to a list of additional device extensions to require.\n"),
            available_since: None,
            ty: "*mut *const ::core::ffi::c_char",
        },
        Field {
            name: "instance_extension_count",
            doc: Some("Number of additional instance extensions to require.\n"),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "instance_extension_names",
            doc: Some("Pointer to a list of additional instance extensions to require.\n"),
            available_since: None,
            ty: "*mut *const ::core::ffi::c_char",
        },
    ],
};
