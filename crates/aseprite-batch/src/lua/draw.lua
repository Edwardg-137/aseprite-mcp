local img=image(target,frame,p.create_if_missing~=false)
local function ink(x,y,c)
  assert(x>=0 and y>=0 and x<spr.width and y<spr.height,"Píxel fuera del lienzo")
  if inside(x,y) then img:drawPixel(x,y,c) end
end

local function line(x,y,x2,y2,c)
  local t=p.thickness or 1
  assert(t>0 and t<=32,"Grosor fuera de rango")
  local dx,dy=math.abs(x2-x),-math.abs(y2-y)
  local sx,sy=x<x2 and 1 or -1,y<y2 and 1 or -1
  local err=dx+dy
  while true do
    for j=0,t-1 do
      for i=0,t-1 do ink(x+i-t//2,y+j-t//2,c) end
    end
    if x==x2 and y==y2 then return end
    local e=2*err
    if e>=dy then err=err+dy x=x+sx end
    if e<=dx then err=err+dx y=y+sy end
  end
end

local x,y=p.x,p.y
local c=p.color and color(p.color)
if op=="draw_pixels" then
  assert(#p.pixels>0,"Faltan píxeles")
  for _,pt in ipairs(p.pixels) do ink(pt.x,pt.y,color(pt.color)) end
elseif op=="draw_rows" or op=="draw_iso_box" then
  local points={}
  local function add(a,b,v) points[#points+1]={a,b,v} end
  if op=="draw_rows" then
    assert(#p.rows>0 and #p.rows[1]>0,"Faltan filas")
    local colors={}
    for k,v in pairs(p.legend) do
      assert(utf8.len(k)==1,"Usa un símbolo por color")
      colors[k]=color(v)
    end
    for j,row in ipairs(p.rows) do
      assert(utf8.len(row)==utf8.len(p.rows[1]),"Filas de distinto ancho")
      local i=x
      for _,code in utf8.codes(row) do
        local k=utf8.char(code)
        if colors[k] then add(i,y+j-1,colors[k])
        else assert(k=="." or k==" ","Símbolo sin color") end
        i=i+1
      end
    end
  else
    local a,d,height=p.w,p.d,p.h
    assert(a>0 and d>0 and a<=32 and d<=32 and height<=64,"Caja fuera de rango")
    local top,left,right=color(p.top),color(p.left),color(p.right)
    local base=y-p.z-height
    for k=0,a+d do
      local l=k<=d and x-2*k or x-2*d+2*(k-d)
      local r=k<=a and x+1+2*k or x+1+2*a-2*(k-a)
      for i=l,r do add(i,base+k,top) end
    end
    local split=x+2*a-2*d
    for i=x-2*d,x+2*a+1 do
      local edge=i<=split and d+(i-x+2*d)//2 or a+d-(i-split)//2
      for j=1,height do add(i,base+edge+j,i<=split and left or right) end
    end
  end
  assert(#points>0,"No hay píxeles que pintar")
  if p.outline then
    local edge=color(p.outline)
    for _,pt in ipairs(points) do
      for _,n in ipairs({{1,0},{-1,0},{0,1},{0,-1}}) do ink(pt[1]+n[1],pt[2]+n[2],edge) end
    end
  end
  for _,pt in ipairs(points) do ink(table.unpack(pt)) end
elseif op=="draw_line" then
  line(p.x1,p.y1,p.x2,p.y2,c)
elseif op=="draw_path" or op=="draw_polygon" then
  local closed=op=="draw_polygon"
  local n=#p.points
  assert(n>=(closed and 3 or 2),"Faltan vértices")
  for i=1,closed and n or n-1 do
    local a,b=p.points[i],p.points[i%n+1]
    line(a.x,a.y,b.x,b.y,c)
  end
  if p.fill then
    for j=y0,y0+h-1 do
      local hits={}
      for i=1,n do
        local a,b=p.points[i],p.points[i%n+1]
        if (a.y<=j)~=(b.y<=j) then hits[#hits+1]=a.x+(j-a.y)*(b.x-a.x)/(b.y-a.y) end
      end
      table.sort(hits)
      for i=1,#hits,2 do
        for k=math.ceil(hits[i]),math.floor(hits[i+1]) do ink(k,j,c) end
      end
    end
  end
elseif op=="draw_rect" or op=="draw_gradient" then
  rect(x,y,p.width,p.height)
  local a,b
  if op=="draw_gradient" then a,b={rgba(p.color_start)},{rgba(p.color_end)} end
  for j=0,p.height-1 do
    for i=0,p.width-1 do
      if a then
        local t=p.horizontal and i/math.max(1,p.width-1) or j/math.max(1,p.height-1)
        local function mix(k) return math.floor(a[k]+(b[k]-a[k])*t+0.5) end
        ink(x+i,y+j,pack(mix(1),mix(2),mix(3),mix(4)))
      elseif p.fill or j==0 or j==p.height-1 or i==0 or i==p.width-1 then ink(x+i,y+j,c) end
    end
  end
elseif op=="draw_ellipse" then
  local rx,ry=p.radius_x,p.radius_y
  assert(rx>0 and ry>0,"Radios inválidos")
  rect(p.center_x-rx,p.center_y-ry,2*rx+1,2*ry+1)
  local function within(i,j) return (i/rx)^2+(j/ry)^2<=1 end
  for j=-ry,ry do
    for i=-rx,rx do
      if within(i,j) and (p.fill or not within(math.abs(i)+1,j) or not within(i,math.abs(j)+1)) then
        ink(p.center_x+i,p.center_y+j,c)
      end
    end
  end
elseif op=="fill_area" then
  assert(inside(x,y),"La semilla debe estar dentro de la región")
  local old=img:getPixel(x,y)
  local stack={}
  local function push(i,j)
    if old~=c and inside(i,j) and img:getPixel(i,j)==old then
      img:drawPixel(i,j,c)
      stack[#stack+1]=j*spr.width+i
    end
  end
  push(x,y)
  while #stack>0 do
    local q=table.remove(stack)
    local i,j=q%spr.width,q//spr.width
    push(i+1,j) push(i-1,j) push(i,j+1) push(i,j-1)
  end
elseif op=="draw_text" then
  local k,space=p.scale,p.letter_spacing or 0
  assert(k>0 and k<=8 and space<=16 and #p.glyphs>0,"Tamaño o texto inválido")
  local width,height=(5*k+space)*#p.glyphs-space,7*k
  local anchors={topleft={0,0},top={1,0},topright={2,0},left={0,1},center={1,1},right={2,1},bottomleft={0,2},bottom={1,2},bottomright={2,2}}
  local a=assert(anchors[p.anchor or "topleft"],"Ancla desconocida")
  x,y=x-width*a[1]//2,y-height*a[2]//2
  rect(x,y,width,height)
  for _,rows in ipairs(p.glyphs) do
    for j=0,height-1 do
      for i=0,5*k-1 do
        if rows[1+j//k] & (16>>(i//k))~=0 then ink(x+i,y+j,c) end
      end
    end
    x=x+5*k+space
  end
end
save(target,frame,img)
