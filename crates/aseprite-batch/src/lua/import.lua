local source=app.open("asset.aseprite")
assert(source,"No se pudo abrir la imagen temporal")
if not target then
  target=spr:newLayer()
  target.name=p.layer
end
local tags={}
for _,tag in ipairs(spr.tags) do
  tags[#tags+1]={tag,tag.toFrame.frameNumber}
end
for i=1,#source.frames do
  local f=frame+i-1
  if f>#spr.frames then
    spr:newEmptyFrame()
    spr.frames[f].duration=(p.durations[i]+0.25)/1000
  end
  local src=source.cels[i].image
  local spec=ImageSpec{width=src.width,height=src.height,colorMode=spr.colorMode,transparentColor=clear}
  local img=Image(spec)
  for it in src:pixels() do
    local px=it()
    img:drawPixel(it.x,it.y,pack(pc.rgbaR(px),pc.rgbaG(px),pc.rgbaB(px),pc.rgbaA(px)))
  end
  local old=target:cel(f)
  if old then
    spr:deleteCel(old)
  end
  spr:newCel(target,f,img,Point(p.x,p.y))
end
for _,saved in ipairs(tags) do
  if saved[1].toFrame.frameNumber~=saved[2] then saved[1].toFrame=saved[2] end
end
source:close()
app.activeSprite=spr
