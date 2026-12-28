-- Conversión RGB <-> HSL. El tono está en [0, 360) y la saturación y la
-- luminosidad en [0, 1]. Los canales RGB de entrada y salida van de 0 a 255.
local function rgb_to_hsl(r, g, b)
    r, g, b = r / 255, g / 255, b / 255
    local maxc = math.max(r, g, b)
    local minc = math.min(r, g, b)
    local l = (maxc + minc) / 2
    if maxc == minc then
        return 0, 0, l
    end
    local d = maxc - minc
    local s
    if l > 0.5 then
        s = d / (2 - maxc - minc)
    else
        s = d / (maxc + minc)
    end
    local h
    if maxc == r then
        h = (g - b) / d
        if g < b then
            h = h + 6
        end
    elseif maxc == g then
        h = (b - r) / d + 2
    else
        h = (r - g) / d + 4
    end
    return h * 60, s, l
end

local function hsl_to_rgb(h, s, l)
    h = h % 360
    if s <= 0 then
        local v = math.floor(l * 255 + 0.5)
        return v, v, v
    end
    local c = (1 - math.abs(2 * l - 1)) * s
    local hp = h / 60
    local x = c * (1 - math.abs(hp % 2 - 1))
    local r1, g1, b1 = 0, 0, 0
    if hp < 1 then
        r1, g1, b1 = c, x, 0
    elseif hp < 2 then
        r1, g1, b1 = x, c, 0
    elseif hp < 3 then
        r1, g1, b1 = 0, c, x
    elseif hp < 4 then
        r1, g1, b1 = 0, x, c
    elseif hp < 5 then
        r1, g1, b1 = x, 0, c
    else
        r1, g1, b1 = c, 0, x
    end
    local m = l - c / 2
    return math.floor((r1 + m) * 255 + 0.5),
        math.floor((g1 + m) * 255 + 0.5),
        math.floor((b1 + m) * 255 + 0.5)
end
