local frame=p.frame or 1
local pc=app.pixelColor
local indexed=spr.colorMode==ColorMode.INDEXED
local gray=spr.colorMode==ColorMode.GRAY
local clear=indexed and spr.transparentColor or 0
local pal=spr.palettes[1]
assert(#spr.palettes<=1,"Hay varias paletas por fotograma")

local function rgba(s)
  assert(type(s)=="string" and s:match("^#%x+$"),"Se esperaba un color hexadecimal")
  if #s==4 then s=s:gsub("%x","%0%0") end
  assert(#s==7 or #s==9,"Usa #RGB, #RRGGBB o #RRGGBBAA")
  return tonumber(s:sub(2,3),16),tonumber(s:sub(4,5),16),tonumber(s:sub(6,7),16),tonumber(s:sub(8,9),16) or 255
end

local function pack(r,g,b,a)
  if a==0 then return clear end
  if indexed then
    for i=0,#pal-1 do
      local c=pal:getColor(i)
      if i~=clear and c.red==r and c.green==g and c.blue==b and c.alpha==a then return i end
    end
    error("El color no existe en la paleta compartida")
  end
  if gray then
    assert(r==g and g==b,"Se requiere un gris")
    return pc.graya(r,a)
  end
  return pc.rgba(r,g,b,a)
end
local function color(s) return pack(rgba(s)) end
local function channels(c)
  if indexed then
    if c==clear then return 0,0,0,0 end
    local v=pal:getColor(c)
    return v.red,v.green,v.blue,v.alpha
  end
  if gray then
    local v=pc.grayaV(c)
    return v,v,v,pc.grayaA(c)
  end
  return pc.rgbaR(c),pc.rgbaG(c),pc.rgbaB(c),pc.rgbaA(c)
end

local function rect(x,y,w,h)
  assert(x and y and w and h and x>=0 and y>=0 and w>0 and h>0 and x+w<=spr.width and y+h<=spr.height,"Región fuera del lienzo")
  return x,y,w,h
end
local x0,y0,w,h=0,0,spr.width,spr.height
if p.region then
  local a,b,c,d=p.region:match("^%s*(%d+)%s*,%s*(%d+)%s*,%s*(%d+)%s*,%s*(%d+)%s*$")
  x0,y0,w,h=rect(tonumber(a),tonumber(b),tonumber(c),tonumber(d))
end
local function inside(x,y) return x>=x0 and x<x0+w and y>=y0 and y<y0+h end

local function image(layer,f,create,reading)
  assert(layer and layer.isImage and not layer.isTilemap and not layer.isBackground,"Se necesita una capa de imagen transparente")
  assert(f>=1 and f<=#spr.frames,"Fotograma fuera de rango")
  local cel=layer:cel(f)
  assert(cel or create,"No existe la celda")
  local img=Image(spr.spec)
  img:clear(clear)
  if cel then
    local src=cel.image
    if not reading then
      for _,other in ipairs(layer.cels) do
        assert(other.frameNumber==f or other.image.id~=src.id,"Celda vinculada a otro fotograma")
      end
    end
    local cx,cy=cel.position.x,cel.position.y
    if cx<0 or cy<0 or cx+src.width>spr.width or cy+src.height>spr.height then
      for it in src:pixels() do
        local gx,gy=cx+it.x,cy+it.y
        if gx<0 or gy<0 or gx>=spr.width or gy>=spr.height then
          assert((indexed and it()==clear) or (not indexed and select(4,channels(it()))==0),"Región fuera del lienzo")
        end
      end
    end
    img:drawImage(src,cel.position,255,BlendMode.SRC)
  end
  return img
end
local function save(layer,f,img)
  local cel=layer:cel(f)
  if cel then
    cel.image=img
    cel.position=Point(0,0)
  else
    spr:newCel(layer,f,img,Point(0,0))
  end
end
