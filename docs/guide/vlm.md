# VLM Vision Detection

When the accessibility tree does not yield a match, the `ax_find_visual` MCP
tool can fall back to a vision model that locates the element from a
screenshot and a natural-language description.

## Where the Model Runs

AXTerminator does not run or configure a vision model itself, and it reads no
VLM API key. It returns a picture, and the agent that called the tool finds the
element in it. Any agent that can look at pictures can use the tool.

## Usage

Call the tool with the connected app and a description:

```json
{
  "name": "ax_find_visual",
  "arguments": {
    "app": "Safari",
    "description": "the blue Save button in the toolbar"
  }
}
```

## How It Works

1. If `AXTERMINATOR_PRIORITY_MODE=explicit` and the accessibility tree already
   holds a candidate scoring at least 0.3 for the description, the tool returns
   that element with `visual_skipped: true` and never takes a screenshot.
2. Otherwise the tool returns a picture of the app's front window, plus the
   window's position on screen in points:
   `"window": {"x": 200, "y": 150, "width": 920, "height": 492}`.
3. Your agent finds the element and estimates its centre as fractions of the
   picture's width and height. Fractions stay right when the picture is shrunk
   and on any display scale.
4. It calls `ax_click_at` with `x = window.x + across * window.width` and
   `y = window.y + down * window.height`, rounded to whole numbers.

For an element halfway across and a quarter down that window, that is
`200 + 0.5 * 920 = 660` and `150 + 0.25 * 492 = 273`.

The picture shows the window even where other windows cover it, but
`ax_click_at` clicks whatever is in front at that point. Bring the window to the
front first.

## Tips

1. **Be specific.** "blue Save button in toolbar" beats "save button".
2. **Use it as a fallback.** `ax_find` against the accessibility tree is faster
   and needs no model round trip.
3. **Set `AXTERMINATOR_PRIORITY_MODE=explicit`** if you want the accessibility
   tree to win whenever it can answer, which skips the screenshot entirely.
