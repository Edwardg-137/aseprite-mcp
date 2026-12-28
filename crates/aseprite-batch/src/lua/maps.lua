app.transaction(function()
  if op=="create_tilemap" then
    local grid=Rectangle(0,0,p.tile_width,p.tile_height)
    spr.gridBounds=grid
    app.command.NewLayer{tilemap=true,top=true,name=p.layer,gridBounds=grid}
  elseif op=="edit_tiles" and p.kind=="place" then
    local x,y,w,h,dx,dy=table.unpack(p.map)
    local cell=target:cel(p.frame)
    local image=Image(w,h,ColorMode.TILEMAP)
    if cell then
      local old=cell.image
      for row=0,old.height-1 do
        for col=0,old.width-1 do
          image:putPixel(col+dx,row+dy,old:getPixel(col,row))
        end
      end
    end
    for _,tile in ipairs(p.tiles) do image:putPixel(tile[1],tile[2],math.tointeger(tile[3])) end
    if cell then
      cell.image=image
      cell.position=Point(x,y)
    else
      spr:newCel(target,p.frame,image,Point(x,y))
    end
  elseif op=="edit_tiles" then
    local tileset=target.tileset
    local tile=p.append and spr:newTile(tileset) or tileset:tile(p.tile_index)
    local image=tile.image:clone()
    if p.append then image:clear(math.tointeger(p.tile_clear)) end
    -- Aseprite interpreta los números JSON como flotantes al decodificarlos.
    for _,pixel in ipairs(p.pixels) do image:putPixel(pixel[1],pixel[2],math.tointeger(pixel[3])) end
    tile.image=image
  else
    local slice
    for _,candidate in ipairs(spr.slices) do
      if candidate.name==p.name then slice=candidate break end
    end
    if p.delete then
      spr:deleteSlice(slice)
    else
      if not slice then
        slice=spr:newSlice(Rectangle(table.unpack(p.slice_bounds)))
        slice.name=p.name
      elseif p.slice_bounds then
        slice.bounds=Rectangle(table.unpack(p.slice_bounds))
      end
      if p.slice_center then slice.center=Rectangle(table.unpack(p.slice_center)) end
      if p.slice_pivot then slice.pivot=Point(table.unpack(p.slice_pivot)) end
    end
  end
end)
