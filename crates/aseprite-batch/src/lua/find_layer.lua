-- Busca una capa por nombre. Primero recorre el árbol en anchura y acepta
-- una coincidencia exacta, de modo que una capa llamada "a/b" sea alcanzable
-- y que gane la más superficial si hay homónimas. Si no hay coincidencia y el
-- texto contiene "/", se interpreta como ruta "grupo/hijo": cada tramo prueba
-- el prefijo más largo y retrocede si no encaja, así "abc/x/y" resuelve tanto
-- un grupo "abc/x" con hijo "y" como la cadena abc -> x -> y.
local function find_layer(spr, name)
    local queue = {}
    for _, layer in ipairs(spr.layers) do
        queue[#queue + 1] = layer
    end
    local head = 1
    while head <= #queue do
        local layer = queue[head]
        head = head + 1
        if layer.name == name then
            return layer
        end
        if layer.isGroup then
            for _, child in ipairs(layer.layers) do
                queue[#queue + 1] = child
            end
        end
    end
    if not string.find(name, "/", 1, true) then
        return nil
    end
    local segs = {}
    for segment in string.gmatch(name, "[^/]+") do
        segs[#segs + 1] = segment
    end
    local function resolve(layers, i)
        for j = #segs, i, -1 do
            local cand = table.concat(segs, "/", i, j)
            for _, layer in ipairs(layers) do
                if layer.name == cand then
                    if j == #segs then
                        return layer
                    end
                    if layer.isGroup then
                        local found = resolve(layer.layers, j + 1)
                        if found then
                            return found
                        end
                    end
                end
            end
        end
        return nil
    end
    return resolve(spr.layers, 1)
end
