local ctx, host = ...
if type(host) ~= "table" then host = {} end
ctx.theme = {text="white", secondary="secondary", success="success", danger="danger"}
ctx.feeds = type(host.feeds) == "table" and host.feeds or {}
ctx.live = type(host.live) == "table" and host.live or {}
ctx.status = type(host.status) == "table" and host.status or {feeds={}, images={}}
ctx.state = type(host.state) == "table" and host.state or {}
ctx.history = type(host.history) == "table" and host.history or nil
ctx.locale = {language=host.language or "en"}
ctx.i18n = function(key) return (host.labels or {})[key] or key end
ctx.format = {
    date = function() return host.date end,
    isoDate = function()
        return string.format("%04d-%02d-%02d", ctx.time.year, ctx.time.month, ctx.time.day)
    end,
    monthDay = function()
        return string.format("%02d-%02d", ctx.time.month, ctx.time.day)
    end,
    temperature = function(celsius, short)
        local v = host.fahrenheit and celsius * 9 / 5 + 32 or celsius
        return math.floor(v + 0.5) .. (short and "°" or host.fahrenheit and "°F" or "°C")
    end,
    currency = function(value, currency)
        local fmt = value < 0.000001 and "%.4e" or value < 1 and "%.6f" or "%.2f"
        return string.format(fmt, value) .. " " .. currency
    end
}
