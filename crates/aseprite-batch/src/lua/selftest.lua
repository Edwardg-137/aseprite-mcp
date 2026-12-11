local function check(cond, message)
    if not cond then
        print("ERROR:" .. message)
        error(message)
    end
end

local function leaf(name)
    local layer = { name = name, isGroup = false }
    return layer
end

local function group(name, children)
    return { name = name, isGroup = true, layers = children }
end

local function near(a, b)
    return math.abs(a - b) < 0.001
end

do
    local deep = leaf("mismo")
    deep.where = "hondo"
    local shallow = leaf("mismo")
    shallow.where = "superficial"
    local oculto = leaf("Boceto/Oculto")
    oculto.mark = "exacto"
    local por_ruta = leaf("Oculto")
    por_ruta.mark = "ruta"
    local cuerpo = leaf("Cuerpo")
    local y_anidado = leaf("y")
    y_anidado.mark = "anidado"
    local y_plano = leaf("y")
    y_plano.mark = "plano"
    local bloque = leaf("abc/x")

    local spr = {
        layers = {
            shallow,
            group("fondo", { deep }),
            group("Boceto", { por_ruta }),
            oculto,
            group("Personaje", { cuerpo }),
            group("abc", { group("x", { y_anidado }) }),
            group("abc/x", { y_plano }),
            bloque,
        },
    }

    check(find_layer(spr, "mismo").where == "superficial", "la BFS debe preferir la capa más superficial")
    check(find_layer(spr, "Boceto/Oculto").mark == "exacto", "un nombre con barra debe ganarle a la ruta")
    check(find_layer(spr, "Personaje/Cuerpo") == cuerpo, "la ruta grupo/capa debe resolver el hijo")
    check(find_layer(spr, "abc/x/y").mark == "plano", "debe ganar el prefijo de grupo más largo")

    local sin_grupo_largo = {
        layers = {
            bloque,
            group("abc", { group("x", { y_anidado }) }),
        },
    }
    check(
        find_layer(sin_grupo_largo, "abc/x/y").mark == "anidado",
        "un prefijo largo que no es grupo debe retroceder"
    )
    check(find_layer(spr, "no/existe") == nil, "una ruta ausente debe devolver nil")
    check(find_layer(spr, "ausente") == nil, "un nombre ausente debe devolver nil")

    local solo_ruta = { layers = { group("Boceto", { por_ruta }) } }
    check(find_layer(solo_ruta, "Boceto/Oculto").mark == "ruta", "sin homónimo exacto vale la ruta")
end

do
    local hijo = { name = "c", isGroup = false, isVisible = false }
    local grupo = { name = "g", isGroup = true, isVisible = false, layers = { hijo } }
    local otro = { name = "o", isGroup = false, isVisible = true }
    check(isolate_layer({ grupo, otro }, hijo) == true, "isolate debe encontrar el objetivo")
    check(hijo.isVisible == true, "el objetivo oculto debe mostrarse")
    check(grupo.isVisible == true, "el grupo ancestro debe mostrarse")
    check(otro.isVisible == false, "el resto debe ocultarse")

    local nieto = { name = "k", isGroup = false, isVisible = false }
    local rama = { name = "g", isGroup = true, isVisible = false, layers = { nieto } }
    check(isolate_layer({ rama }, rama) == true, "aislar un grupo")
    check(rama.isVisible == true and nieto.isVisible == false, "los hijos del grupo conservan su visibilidad")
    check(isolate_layer({ rama }, otro) == false, "un objetivo ajeno no se encuentra")
end

do
    local drew = false
    Image = function(w, h, mode)
        return {
            width = w,
            height = h,
            mode = mode,
            drawImage = function()
                drew = true
            end,
        }
    end
    Point = function(x, y)
        return { x = x, y = y }
    end

    local created = nil
    local spr = {
        width = 4,
        height = 3,
        colorMode = "rgb",
        newCel = function(_, layer, frame, img, pos)
            created = { layer = layer, frame = frame, img = img, pos = pos }
            return created
        end,
    }
    local layer = {
        cel = function(self)
            return self._cel
        end,
    }
    local frame = {}

    check(normalize_cel(spr, layer, frame, false) == nil, "sin cel y sin crear debe devolver nil")
    local nuevo = normalize_cel(spr, layer, frame, true)
    check(nuevo == created, "crear debe pasar por newCel")
    check(created.pos.x == 0 and created.pos.y == 0, "el cel nuevo nace en (0, 0)")
    check(created.img.width == 4 and created.img.height == 3, "el cel nuevo cubre el lienzo")

    drew = false
    layer._cel = {
        position = { x = 0, y = 0 },
        image = { width = 4, height = 3 },
    }
    local igual = normalize_cel(spr, layer, frame, true)
    check(igual == layer._cel and drew == false, "un cel ya normalizado no se redibuja")

    drew = false
    layer._cel = {
        position = { x = 2, y = 1 },
        image = { width = 1, height = 1 },
    }
    local movido = normalize_cel(spr, layer, frame, true)
    check(movido == layer._cel and drew == true, "un cel desplazado se copia al lienzo")
    check(layer._cel.position.x == 0 and layer._cel.position.y == 0, "la posición queda en el origen")
    check(layer._cel.image.width == 4 and layer._cel.image.height == 3, "la imagen pasa a medir el sprite")
end

do
    local calls = 0
    local img = {
        width = 2,
        height = 2,
        putPixel = function(_, x, y, color)
            calls = calls + 1
            check(x == 1 and y == 0 and color == 9, "pset escribe la coordenada interior")
        end,
    }
    pset(img, 1, 0, 9)
    pset(img, -1, 0, 1)
    pset(img, 2, 0, 1)
    pset(img, 0, 2, 1)
    check(calls == 1, "pset ignora lo que cae fuera")
end

do
    local r, g, b = hsl_to_rgb(0, 1, 0.5)
    check(r == 255 and g == 0 and b == 0, "HSL rojo")
    local h, s, l = rgb_to_hsl(255, 0, 0)
    check(near(h, 0) and near(s, 1) and near(l, 0.5), "RGB rojo")
    local r2, g2, b2 = hsl_to_rgb(120, 1, 0.5)
    check(r2 == 0 and g2 == 255 and b2 == 0, "HSL verde")
    local r3, g3, b3 = hsl_to_rgb(240, 1, 0.5)
    check(r3 == 0 and g3 == 0 and b3 == 255, "HSL azul")
    local g1, g2b, g3b = hsl_to_rgb(30, 0, 0.5)
    check(g1 == 128 and g2b == 128 and g3b == 128, "HSL gris")
    local h0, s0, l0 = rgb_to_hsl(10, 10, 10)
    check(h0 == 0 and s0 == 0 and near(l0, 10 / 255), "RGB gris")
    local r4, g4, b4 = hsl_to_rgb(-30, 1, 0.5)
    local r5, g5, b5 = hsl_to_rgb(330, 1, 0.5)
    check(r4 == r5 and g4 == g5 and b4 == b5, "el tono negativo se envuelve")
end

print("SNIPPETS_OK")
