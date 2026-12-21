return {
    name = "Watchlist", size = {2, 1}, refresh = 60,
    render = function(ctx)
        local quotes = ctx.data.quotes
        local quote = quotes[1 + math.floor(ctx.time.unix / 60) % #quotes]
        return ui.card {
            ui.text(quote.symbol),
            ui.number(string.format("%.2f", quote.price)),
            ui.bars(quote.history)
        }
    end
}
