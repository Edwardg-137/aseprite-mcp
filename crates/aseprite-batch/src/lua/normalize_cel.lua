-- Sustituye la imagen del cel por una del tamaño del lienzo anclada en (0, 0),
-- para poder pintar en coordenadas globales del sprite. Con `create` crea el
-- cel si la capa no tiene imagen en ese frame.
local function normalize_cel(spr, layer, frame, create)
    local cel = layer:cel(frame)
    if not cel then
        if not create then
            return nil
        end
        local img = Image(spr.width, spr.height, spr.colorMode)
        return spr:newCel(layer, frame, img, Point(0, 0))
    end
    if cel.position.x == 0 and cel.position.y == 0
        and cel.image.width == spr.width and cel.image.height == spr.height then
        return cel
    end
    local img = Image(spr.width, spr.height, spr.colorMode)
    img:drawImage(cel.image, cel.position)
    cel.image = img
    cel.position = Point(0, 0)
    return cel
end
