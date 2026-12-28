if op=="set_palette" then
  assert(p.colors or p.color_mode,"Faltan colores o modo de color")
  assert(not indexed and not p.color_mode or p.confirm_global,"La operación alcanza el sprite completo. Requiere confirm_global")
  if p.colors then
    assert(#p.colors>0 and #p.colors<=256,"Se requieren de 1 a 256 colores")
    if indexed then
      assert(clear<#p.colors,"Falta el índice transparente")
      for _,cel in ipairs(spr.cels) do
        for it in cel.image:pixels() do assert(it()<#p.colors,"La paleta dejaría índices sin color") end
      end
    end
    local next=Palette(#p.colors)
    for i,v in ipairs(p.colors) do next:setColor(i-1,Color(rgba(v))) end
    spr:setPalette(next)
  end
  if p.color_mode then
    local modes={rgba="rgb",rgb="rgb",gris="grayscale",gray="grayscale",grayscale="grayscale",indexed="indexed",indexado="indexed"}
    local mode=assert(modes[p.color_mode],"Modo de color desconocido")
    app.command.ChangePixelFormat{ui=false,format=mode}
    assert(spr.colorMode==({rgb=ColorMode.RGB,grayscale=ColorMode.GRAY,indexed=ColorMode.INDEXED})[mode],"Falló la conversión")
  end
  return
end

if op=="quantize_palette" and p.action=="extract" then
  assert(not indexed and p.confirm_global and not p.region and not p.frame and not p.end_frame and not target,"La extracción requiere alcance global en un sprite no indexado")
  assert(p.max_colors and p.max_colors>=1 and p.max_colors<=256,"max_colors debe estar entre 1 y 256")
  app.command.ColorQuantization{ui=false,maxColors=p.max_colors,withAlpha=p.with_alpha==true}
  assert(#spr.palettes[1]<=p.max_colors,"Falló la extracción de paleta")
  return
end

local function clamp(v) return math.max(0,math.min(255,math.floor(v+0.5))) end
local function unit(v) return math.max(0,math.min(1,v)) end
local function adjust(r,g,b,a)
  if p.kind=="invert" then return pack(255-r,255-g,255-b,a) end
  if p.kind=="brightness" then
    local function change(v) return clamp((v-127.5)*(1+(p.contrast or 0)/100)+127.5+(p.brightness or 0)*2.55) end
    return pack(change(r),change(g),change(b),a)
  end
  local hue,s,l=rgb_to_hsl(r,g,b)
  local rr,gg,bb=hsl_to_rgb(hue+(p.hue or 0),unit(s+(p.saturation or 0)/100),unit(l+(p.lightness or 0)/100))
  return pack(rr,gg,bb,a)
end

local matrices={
  ["blur-3x3"]={1,1,1,1,1,1,1,1,1,9,0},
  ["sharpen-3x3"]={0,-1,0,-1,5,-1,0,-1,0,1,0},
  ["edges-find"]={-1,-1,-1,-1,8,-1,-1,-1,-1,1,0},
  ["misc-emboss"]={-2,-1,0,-1,1,1,0,1,2,1,128}
}
local kernel=matrices[p.matrix]
local swaps={}
local pattern={0,8,2,10,12,4,14,6,3,11,1,9,15,7,13,5}
local first,second
if op=="apply_convolution" then assert(kernel,"Matriz desconocida")
elseif op=="adjust_color" then
  assert(p.kind=="invert" or p.kind=="brightness" and (p.brightness or p.contrast) or p.kind=="hsl" and (p.hue or p.lightness or p.saturation),"Ajuste inválido o incompleto")
  assert(math.abs(p.hue or 0)<=180 and math.max(math.abs(p.saturation or 0),math.abs(p.lightness or 0),math.abs(p.brightness or 0),math.abs(p.contrast or 0))<=100,"Ajuste fuera de rango")
elseif op=="replace_color" then
  local function pair(a,b) swaps[#swaps+1]={{rgba(a)},{rgba(b)}} end
  if p.from_color or p.to_color then pair(p.from_color,p.to_color) end
  for _,m in ipairs(p.mappings or {}) do pair(m.from,m.to) end
  assert(#swaps>0,"Faltan sustituciones")
elseif op=="quantize_palette" then
  assert(p.action=="snap" and not p.max_colors and not indexed and #pal>0,"Se requiere snap en modo no indexado y una paleta")
elseif op=="dither" then
  x0,y0,w,h=rect(p.x,p.y,p.width,p.height)
  if p.kind=="gradient" then
    assert(p.horizontal~=nil,"Indica la dirección")
    first,second=color(p.color_start),color(p.color_end)
  else
    assert(p.kind=="pattern" and p.density and p.density>=0 and p.density<=1,"Se requiere pattern y densidad de 0 a 1")
    first,second=color(p.color_a),color(p.color_b)
  end
elseif op=="outline" then first=color(p.color) end

local last=p.end_frame==0 and #spr.frames or p.end_frame or frame
assert(last>=frame and last<=#spr.frames,"Rango inválido")
for f=frame,last do
  local src=image(target,f,op=="dither" and p.create_if_missing~=false)
  local img=src:clone()
  local function sample(x,y)
    return channels(src:getPixel(math.max(0,math.min(spr.width-1,x)),math.max(0,math.min(spr.height-1,y))))
  end
  local function filter(x,y)
    local r,g,b,a=sample(x,y)
    if op=="dither" then
      local t=p.density
      if p.kind=="gradient" then t=p.horizontal and (x-x0)/math.max(1,w-1) or (y-y0)/math.max(1,h-1) end
      return t*16>pattern[(y%4)*4+x%4+1] and second or first
    elseif op=="outline" and a==0 then
      for j=-1,1 do
        for i=-1,1 do
          if (p.diagonals or i*j==0) and select(4,sample(x+i,y+j))>0 then return first end
        end
      end
    elseif a==0 then return
    elseif op=="replace_color" then
      for _,m in ipairs(swaps) do
        local v=m[1]
        if math.max(math.abs(r-v[1]),math.abs(g-v[2]),math.abs(b-v[3]))<=(p.tolerance or 0) then
          return pack(m[2][1],m[2][2],m[2][3],a)
        end
      end
    elseif op=="adjust_color" then return adjust(r,g,b,a)
    elseif op=="quantize_palette" then
      local best,dist=nil,math.huge
      for i=0,#pal-1 do
        local v=pal:getColor(i)
        local d=(v.red-r)^2+(v.green-g)^2+(v.blue-b)^2
        if d<dist and v.alpha>0 then best,dist=v,d end
      end
      assert(best,"No hay colores utilizables")
      return pack(best.red,best.green,best.blue,a)
    elseif kernel then
      local rr,gg,bb=0,0,0
      for j=-1,1 do
        for i=-1,1 do
          local u,v,z=sample(x+i,y+j)
          local k=kernel[5+3*j+i]
          rr,gg,bb=rr+k*u,gg+k*v,bb+k*z
        end
      end
      local function value(v) return clamp(v/kernel[10]+kernel[11]) end
      return pack(value(rr),value(gg),value(bb),a)
    end
  end
  for j=y0,y0+h-1 do
    for i=x0,x0+w-1 do
      local c=filter(i,j)
      if c then img:drawPixel(i,j,c) end
    end
  end
  save(target,f,img)
end
