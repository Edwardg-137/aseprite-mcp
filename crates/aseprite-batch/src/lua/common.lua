assert(spr,"Falta el sprite de entrada")
if p.restore_blank_palette and #spr.palettes==1 then spr:setPalette(Palette(256)) end
local layers={}
local function collect(parent)
  for _,layer in ipairs(parent.layers) do
    layers[#layers+1]=layer
    if layer.isGroup then collect(layer) end
  end
end
collect(spr)
local target=layers[p.layer_index]
