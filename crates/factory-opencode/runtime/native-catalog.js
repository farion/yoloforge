// LiteLLM deployments expose metadata, not necessarily public model IDs.
// Prefer native catalog entries for the underlying model and overlay only
// explicit deployment limits/capabilities supplied by LiteLLM.
export function liteLlmModels(models, payload, templates) {
  const entries = new Map((payload?.data ?? []).map(item => [item.model_name,item]))
  const positive = value => Number.isSafeInteger(value) && value > 0
  return models.map(model => {
    const deployment = entries.get(model.id)
    if (!deployment) return model
    const info = deployment.model_info ?? {}
    const upstream = info.base_model ?? deployment.litellm_params?.model
    const source = templates.find(candidate => candidate.id === upstream ||
      `${candidate.providerID}/${candidate.id}` === upstream)
    const result = {...structuredClone(source ?? model),id:model.id,modelID:model.id,
      providerID:model.providerID,canonical:model.canonical,package:model.package,
      settings:model.settings,headers:model.headers,body:model.body}
    result.limit = {...result.limit}
    if (positive(info.max_input_tokens)) {
      result.limit.input = info.max_input_tokens
      result.limit.context = info.max_input_tokens
    }
    if (positive(info.max_output_tokens)) result.limit.output = info.max_output_tokens
    result.capabilities = {...result.capabilities}
    if (typeof info.supports_function_calling === "boolean") {
      result.capabilities.tools = info.supports_function_calling
    }
    if (info.supports_vision === true && !result.capabilities.input.includes("image")) {
      result.capabilities.input = [...result.capabilities.input,"image"]
    }
    return result
  })
}
