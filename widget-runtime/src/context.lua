local ctx, host = ...
if type(host) ~= "table" then host = {} end
ctx.theme = {text="white", secondary="secondary", success="success", danger="danger"}
ctx.i18n = function(key) return (host.labels or {})[key] or key end
ctx.format = {
    date = function() return host.date end,
    temperature = function(celsius)
        local v = host.fahrenheit and celsius * 9 / 5 + 32 or celsius
        return math.floor(v + 0.5) .. (host.fahrenheit and "°F" or "°C")
    end,
    currency = function(value, currency)
        local fmt = value < 0.000001 and "%.4e" or value < 1 and "%.6f" or "%.2f"
        return string.format(fmt, value) .. " " .. currency
    end
}
