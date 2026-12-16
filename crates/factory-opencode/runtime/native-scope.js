// Host identity adapter only. Provider discovery, protocol selection and request
// hooks are executed from the pinned native OpenCode plugins, not reimplemented.
export function scopedProviderEditor(editor, access, canonical) {
  const record = value => value && ({
    provider: { ...value.provider, id: canonical },
    models: new Map([...value.models].map(([id,model]) => [id,{...model,providerID:canonical}])),
  })
  const models = {
    set: (_, values) => editor.models.set(access.id, values
      .filter(model => access.models.includes(model.id))
      .map(model => ({...model,providerID:access.id,settings:{...model.settings,apiKey:false}}))),
    update: (_, id, update) => {
      if (!access.models.includes(id)) return
      editor.models.update(access.id,id,draft => {
        update(draft)
        draft.providerID = access.id
        draft.settings = {...draft.settings,apiKey:false}
      })
    },
    remove: (_, id) => editor.models.remove(access.id,id),
  }
  return {
    list: () => { const item = record(editor.get(access.id)); return item ? [item] : [] },
    get: id => id === canonical ? record(editor.get(access.id)) : undefined,
    add: definition => editor.add({
      info: {...definition.info,id:access.id,integrationID:access.id,canonical,
        activation:"enabled",settings:{...definition.info.settings,apiKey:false}},
      models: definition.models.filter(model => access.models.includes(model.id))
        .map(model => ({...model,providerID:access.id,
          settings:{...model.settings,apiKey:false}})),
      // Delegated connections are deliberately not persisted/activated locally.
    }),
    update: (_, update) => editor.update(access.id,draft => {
      update(draft)
      draft.id = access.id
      draft.integrationID = access.id
      draft.settings = {...draft.settings,apiKey:false}
    }),
    remove: () => editor.remove(access.id),
    models,
  }
}

export function scopedModelEditor(editor, access, canonical) {
  const read = model => model && ({...model,providerID:canonical})
  const providers = scopedProviderEditor(editor.provider,access,canonical)
  return {
    list: () => editor.list(access.id).map(read),
    get: (_, id) => read(editor.get(access.id,id)),
    update: (_, id, update) => {
      if (access.models.includes(id)) editor.update(access.id,id,update)
    },
    remove: (_, id) => editor.remove(access.id,id),
    provider: providers,
  }
}
