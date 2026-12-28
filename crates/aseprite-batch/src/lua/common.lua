assert(spr,"Falta el sprite de entrada")
local layers={}
local function collect(parent)
  for _,layer in ipairs(parent.layers) do
    layers[#layers+1]=layer
    if layer.isGroup then collect(layer) end
  end
end
collect(spr)
local target=layers[p.layer_index]
