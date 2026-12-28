if op=="resize_canvas" or op=="crop_canvas" then
  assert(p.width>0 and p.height>0 and p.width*p.height<=16777216,"Dimensiones no permitidas")
  if op=="resize_canvas" then
    spr:resize(p.width,p.height)
  else
    rect(p.x,p.y,p.width,p.height)
    spr:crop(Rectangle(p.x,p.y,p.width,p.height))
  end
  assert(spr.width==p.width and spr.height==p.height,"Tamaño de salida incorrecto")
  return
end

local src=image(target,frame,false,op=="copy_region")
local layer=layers[p.target_layer_index] or target
local dest=p.target_frame or frame
local img=image(layer,dest,true)
if op=="move_region" or op=="copy_region" then
  rect(p.x,p.y,p.width,p.height)
  rect(p.dest_x,p.dest_y,p.width,p.height)
  if op=="move_region" then
    for j=p.y,p.y+p.height-1 do
      for i=p.x,p.x+p.width-1 do img:drawPixel(i,j,clear) end
    end
  end
  for j=0,p.height-1 do
    for i=0,p.width-1 do
      local c=src:getPixel(p.x+i,p.y+j)
      if select(4,channels(c))>0 then img:drawPixel(p.dest_x+i,p.dest_y+j,c) end
    end
  end
elseif op=="erase_region" then
  if p.x or p.y or p.width or p.height then x0,y0,w,h=rect(p.x,p.y,p.width,p.height)
  else assert(p.color,"Falta un color o un rectángulo") end
  assert(not p.tolerance or p.color,"La tolerancia requiere un color")
  local t=p.tolerance or 0
  local a=p.color and {rgba(p.color)}
  for j=y0,y0+h-1 do
    for i=x0,x0+w-1 do
      local r,g,b=channels(src:getPixel(i,j))
      if not a or math.max(math.abs(r-a[1]),math.abs(g-a[2]),math.abs(b-a[3]))<=t then img:drawPixel(i,j,clear) end
    end
  end
else
  if op=="rotate" then
    assert(p.angle==180 or (p.angle==90 or p.angle==270) and w==h,"Usa 90 o 270 en un cuadrado, o 180")
  else assert(p.direction=="horizontal" or p.direction=="vertical","Dirección desconocida") end
  for j=0,h-1 do
    for i=0,w-1 do
      local a,b=i,j
      if p.direction=="horizontal" then a=w-1-i
      elseif p.direction=="vertical" then b=h-1-j
      elseif p.angle==180 then a,b=w-1-i,h-1-j
      elseif p.angle==90 then a,b=h-1-j,i
      else a,b=j,w-1-i end
      img:drawPixel(x0+a,y0+b,src:getPixel(x0+i,y0+j))
    end
  end
end
save(layer,dest,img)
