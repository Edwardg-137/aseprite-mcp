local function checked_name(name, parent, except)
  assert(name and name~="" and #name<=65535 and not name:find("[/\000-\031\127]") and not name:match("^ ") and not name:match(" $"),"Nombre inválido")
  for _,other in ipairs(parent.layers) do
    assert(other==except or other.name~=name,"Nombre repetido dentro del grupo")
  end
  return name
end

local function editable_tree(layer)
  assert(layer.isEditable and not layer.isReference,"Hay una capa bloqueada o de referencia")
  if layer.isGroup then
    for _,sub in ipairs(layer.layers) do editable_tree(sub) end
  end
end

local function group(name)
  if not name or name=="" then return spr end
  local parent=layers[p.parent_group_index or p.group_index]
  assert(parent and parent.isGroup,"Se esperaba un grupo")
  return parent
end

if op=="add_layer" or op=="add_group" then
  local parent=group(p.group or p.parent_group)
  local name=checked_name(p.layer_name or p.group_name,parent)
  local layer=op=="add_group" and spr:newGroup() or spr:newLayer()
  layer.parent=parent
  layer.name=name
elseif op=="delete_layer" then
  editable_tree(target)
  assert(#spr.layers>1 or target.parent~=spr,"No se puede eliminar la última capa")
  spr:deleteLayer(target)
elseif op=="rename_layer" then
  target.name=checked_name(p.new_name,target.parent,target)
elseif op=="duplicate_layer" then
  assert(not target.isGroup and not target.isTilemap,"Solo se duplican capas de imagen")
  local parent=p.group and p.group~="" and group(p.group) or target.parent
  local name=checked_name(p.new_name or target.name.." copia",parent)
  local copy=spr:newLayer()
  copy.parent=parent
  copy.name=name
  copy.opacity=target.opacity
  copy.blendMode=target.blendMode
  copy.isVisible=target.isVisible
  if parent==target.parent then copy.stackIndex=target.stackIndex+1 end
  for _,cel in ipairs(target.cels) do
    local c=spr:newCel(copy,cel.frame,cel.image:clone(),cel.position)
    c.opacity=cel.opacity
    c.zIndex=cel.zIndex
    c.data=cel.data
  end
elseif op=="reorder_layer" then
  assert(p.position>=1 and p.position<=#target.parent.layers,"Posición fuera de rango")
  target.stackIndex=p.position
  assert(target.stackIndex==p.position,"No se pudo cambiar la posición")
elseif op=="set_layer_props" then
  assert(p.visible~=nil or p.opacity or p.blend_mode,"Faltan propiedades")
  if p.visible~=nil then target.isVisible=p.visible end
  if p.opacity then target.opacity=p.opacity end
  if p.blend_mode then
    local mode=BlendMode[p.blend_mode:upper():gsub(" ","_")]
    assert(type(mode)=="number","Modo de mezcla desconocido")
    target.blendMode=mode
  end
elseif op=="merge_layers" then
  if p.action=="flatten" then
    assert(not target,"flatten abarca todo el sprite")
    for _,layer in ipairs(layers) do
      assert(layer.isVisible and layer.isEditable and not layer.isReference,"Hay capas ocultas, bloqueadas o de referencia")
    end
    spr:flatten()
  else
    assert(p.action=="down" and target and target.stackIndex>1,"Se requiere down y una capa inferior")
    local parent=target.parent
    local count=#parent.layers
    local below=parent.layers[target.stackIndex-1]
    editable_tree(target)
    editable_tree(below)
    assert(target.isVisible and below.isVisible and not target.isGroup and not below.isGroup,"Se requieren dos capas visibles")
    app.activeLayer=target
    app.command.MergeDownLayer{ui=false}
    assert(#parent.layers==count-1,"La fusión no se completó")
  end
end
