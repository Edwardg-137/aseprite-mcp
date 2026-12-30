-- Las posiciones, el alcance y las duraciones ya fueron resueltos por Rust.
local function set_duration(frame, ms)
  -- El setter de Aseprite convierte los segundos a milisegundos truncando.
  frame.duration = (ms + 0.25) / 1000
end

local cached = {}
local function snapshot(fi, li)
  local by_layer = cached[fi]
  if not by_layer then by_layer = {}; cached[fi] = by_layer end
  local info = by_layer[li]
  if not info then
    local cel = assert(layers[li]:cel(fi), "Falta la celda de origen")
    info = { image = cel.image:clone(), z = cel.zIndex, data = cel.data,
             color = cel.color, properties = cel.properties }
    by_layer[li] = info
  end
  return info
end

local function round(n)
  local nearest = math.floor(n + 0.5)
  if math.abs(n - nearest) < 1e-9 then n = nearest end
  return math.floor(n + 0.5)
end

local function raster(image, r)
  local spec = image.spec
  spec.width, spec.height = r.width, r.height
  local out = Image(spec)
  local fill = spr.colorMode == ColorMode.INDEXED and spr.transparentColor or 0
  local inv = r.rotation
  for y = 0, r.height - 1 do
    for x = 0, r.width - 1 do
      local sx, sy
      if inv then
        sx = round(inv.c * x - inv.s * y + inv.x)
        sy = round(inv.s * x + inv.c * y + inv.y)
      else
        sx = math.floor(x * image.width / r.width)
        sy = math.floor(y * image.height / r.height)
      end
      local color = fill
      if sx >= 0 and sx < image.width and sy >= 0 and sy < image.height then
        color = image:getPixel(sx, sy)
      end
      out:drawPixel(x, y, color)
    end
  end
  return out
end

if p.transfer then
  local t = p.transfer
  local source = assert(app.open("asset.aseprite"), "No se pudo abrir el sprite temporal de origen")
  assert(spr.colorMode ~= ColorMode.INDEXED or (#source.palettes == 1 and #spr.palettes == 1),
         "La transferencia no admite paletas indexadas por fotograma")
  local source_layers = {}
  local function collect_source(parent)
    for _, layer in ipairs(parent.layers) do
      source_layers[#source_layers + 1] = layer
      if layer.isGroup then collect_source(layer) end
    end
  end
  collect_source(source)
  local from, to = source_layers[t.source_layer], layers[t.target_layer]
  app.activeSprite = spr
  app.transaction(function()
    for _, row in ipairs(t.rows) do
      local original, root, frame = from:cel(row[1]), from:cel(row[2]), row[3]
      local old = to:cel(frame)
      if old then spr:deleteCel(old) end
      local new = spr:newCel(to, frame, root.image:clone(), original.position)
      new.opacity, new.zIndex = original.opacity, original.zIndex
      new.data, new.color, new.properties = root.data, root.color, root.properties
    end
  end)
  source:close()
  app.activeSprite = spr
end

app.transaction(function()
  local t = p.timeline
  if t then
    if t.delete_first then
      for i = t.delete_last, t.delete_first, -1 do spr:deleteFrame(i) end
    elseif t.copy_last then
      for _ = 1, t.append do set_duration(spr:newFrame(), t.duration) end
    elseif t.durations then
      for _, ms in ipairs(t.durations) do set_duration(spr:newEmptyFrame(), ms) end
    else
      for i = t.first, t.last do set_duration(spr.frames[i], t.duration) end
    end
  end

  local tag_edit = p.tag_edit
  if tag_edit then
    local chosen
    for _, tag in ipairs(spr.tags) do
      if tag.name == tag_edit.name then chosen = tag; break end
    end
    if tag_edit.delete then
      spr:deleteTag(assert(chosen, "Falta la etiqueta"))
    else
      if chosen then
        chosen.fromFrame, chosen.toFrame = tag_edit.first, tag_edit.last
      else
        chosen = spr:newTag(tag_edit.first, tag_edit.last)
        chosen.name = tag_edit.name
      end
      chosen.aniDir = tag_edit.direction
    end
  end

  local edits = p.cel_edits or {}
  for _, row in ipairs(edits) do
    local fi, li, edit = table.unpack(row)
    if edit then
      if edit.source and edit.source ~= fi then snapshot(edit.source, li) end
      if edit.raster then snapshot(edit.image_source or edit.source, li) end
    end
  end
  for _, row in ipairs(edits) do
    local fi, li, edit = table.unpack(row)
    local layer = layers[li]
    local cel = layer:cel(fi)
    if not edit then
      if cel then spr:deleteCel(cel) end
    else
      local pos = Point(edit.x, edit.y)
      local image
      if edit.raster then
        image = raster(snapshot(edit.image_source or edit.source, li).image, edit.raster)
      end
      if edit.source ~= fi then
        local src = edit.source and snapshot(edit.source, li)
        if not image then
          image = src and src.image or Image(spr.spec)
          if not src then image:clear(spr.colorMode == ColorMode.INDEXED and spr.transparentColor or 0) end
        end
        cel = spr:newCel(layer, fi, image, pos)
        if src then
          cel.zIndex, cel.data, cel.color, cel.properties = src.z, src.data, src.color, src.properties
        end
      elseif image then
        cel.image = image
      end
      cel.position, cel.opacity = pos, edit.opacity
    end
  end
end)
