--!strict
-- Small UI kit for the dock widget. Colours come from the Studio theme and
-- update when the user switches between light and dark.

local Ui = {}

local C = Enum.StudioStyleGuideColor
local M = Enum.StudioStyleGuideModifier

type Themed = { inst: Instance, prop: string, color: Enum.StudioStyleGuideColor, modifier: Enum.StudioStyleGuideModifier? }
local themed: { Themed } = {}

local FONT = Font.new("rbxasset://fonts/families/SourceSansPro.json")
local FONT_BOLD = Font.new("rbxasset://fonts/families/SourceSansPro.json", Enum.FontWeight.Bold)

local function theme(inst: Instance, prop: string, color: Enum.StudioStyleGuideColor, modifier: Enum.StudioStyleGuideModifier?)
	table.insert(themed, { inst = inst, prop = prop, color = color, modifier = modifier })
	local t = settings().Studio.Theme :: StudioTheme
	;(inst :: any)[prop] = t:GetColor(color, modifier or M.Default)
end

function Ui.applyTheme()
	local t = settings().Studio.Theme :: StudioTheme
	for _, item in themed do
		pcall(function()
			(item.inst :: any)[item.prop] = t:GetColor(item.color, item.modifier or M.Default)
		end)
	end
end

function Ui.corner(parent: Instance, radius: number?)
	local c = Instance.new("UICorner")
	c.CornerRadius = UDim.new(0, radius or 4)
	c.Parent = parent
end

function Ui.list(parent: Instance, padding: number?, horizontal: boolean?)
	local l = Instance.new("UIListLayout")
	l.SortOrder = Enum.SortOrder.LayoutOrder
	l.Padding = UDim.new(0, padding or 6)
	if horizontal then
		l.FillDirection = Enum.FillDirection.Horizontal
		l.VerticalAlignment = Enum.VerticalAlignment.Center
	end
	l.Parent = parent
	return l
end

function Ui.padding(parent: Instance, px: number)
	local p = Instance.new("UIPadding")
	p.PaddingTop = UDim.new(0, px)
	p.PaddingBottom = UDim.new(0, px)
	p.PaddingLeft = UDim.new(0, px)
	p.PaddingRight = UDim.new(0, px)
	p.Parent = parent
end

local order = 0
local function nextOrder(): number
	order += 1
	return order
end
Ui.nextOrder = nextOrder

-- The scrolling page everything sits on.
function Ui.page(widget: DockWidgetPluginGui): ScrollingFrame
	local page = Instance.new("ScrollingFrame")
	page.Size = UDim2.fromScale(1, 1)
	page.BorderSizePixel = 0
	page.ScrollBarThickness = 6
	page.AutomaticCanvasSize = Enum.AutomaticSize.Y
	page.CanvasSize = UDim2.new()
	theme(page, "BackgroundColor3", C.MainBackground)
	theme(page, "ScrollBarImageColor3", C.ScrollBar)
	Ui.list(page, 10)
	Ui.padding(page, 10)
	page.Parent = widget
	return page
end

-- A bordered card with a heading.
function Ui.section(parent: Instance, title: string): Frame
	local f = Instance.new("Frame")
	f.Size = UDim2.new(1, 0, 0, 0)
	f.AutomaticSize = Enum.AutomaticSize.Y
	f.LayoutOrder = nextOrder()
	theme(f, "BackgroundColor3", C.Item)
	local stroke = Instance.new("UIStroke")
	stroke.Parent = f
	theme(stroke, "Color", C.Border)
	Ui.corner(f, 6)
	Ui.padding(f, 8)
	Ui.list(f, 6)
	f.Parent = parent
	local h = Ui.label(f, title, { bold = true, dim = true, size = 13 })
	h.Text = string.upper(title)
	return f
end

export type LabelOpts = { bold: boolean?, dim: boolean?, size: number?, wrap: boolean? }

function Ui.label(parent: Instance, text: string, opts: LabelOpts?): TextLabel
	local o: LabelOpts = opts or {}
	local l = Instance.new("TextLabel")
	l.BackgroundTransparency = 1
	l.Size = UDim2.new(1, 0, 0, 0)
	l.AutomaticSize = Enum.AutomaticSize.Y
	l.FontFace = if o.bold then FONT_BOLD else FONT
	l.TextSize = o.size or 15
	l.TextWrapped = if o.wrap == false then false else true
	l.TextXAlignment = Enum.TextXAlignment.Left
	l.RichText = false
	l.Text = text
	l.LayoutOrder = nextOrder()
	theme(l, "TextColor3", if o.dim then C.DimmedText else C.MainText)
	l.Parent = parent
	return l
end

function Ui.row(parent: Instance, height: number?): Frame
	local f = Instance.new("Frame")
	f.BackgroundTransparency = 1
	f.Size = UDim2.new(1, 0, 0, height or 28)
	f.LayoutOrder = nextOrder()
	Ui.list(f, 6, true)
	f.Parent = parent
	return f
end

function Ui.button(parent: Instance, text: string, primary: boolean?, width: UDim?): TextButton
	local b = Instance.new("TextButton")
	b.AutoButtonColor = true
	b.Size = UDim2.new(width or UDim.new(1, 0), UDim.new(0, 28))
	b.FontFace = if primary then FONT_BOLD else FONT
	b.TextSize = 15
	b.Text = text
	b.LayoutOrder = nextOrder()
	if primary then
		theme(b, "BackgroundColor3", C.DialogMainButton)
		theme(b, "TextColor3", C.DialogMainButtonText)
	else
		theme(b, "BackgroundColor3", C.Button)
		theme(b, "TextColor3", C.ButtonText)
		local stroke = Instance.new("UIStroke")
		stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
		stroke.Parent = b
		theme(stroke, "Color", C.ButtonBorder)
	end
	Ui.corner(b)
	b.Parent = parent
	return b
end

function Ui.setEnabled(b: TextButton, enabled: boolean)
	b.Active = enabled
	b.AutoButtonColor = enabled
	b.TextTransparency = if enabled then 0 else 0.5
	b.BackgroundTransparency = if enabled then 0 else 0.4
end

function Ui.textbox(parent: Instance, placeholder: string, width: UDim?): TextBox
	local t = Instance.new("TextBox")
	t.Size = UDim2.new(width or UDim.new(1, 0), UDim.new(0, 28))
	t.ClearTextOnFocus = false
	t.FontFace = FONT
	t.TextSize = 15
	t.Text = ""
	t.PlaceholderText = placeholder
	t.TextXAlignment = Enum.TextXAlignment.Left
	t.ClipsDescendants = true
	t.LayoutOrder = nextOrder()
	theme(t, "BackgroundColor3", C.InputFieldBackground)
	theme(t, "TextColor3", C.MainText)
	theme(t, "PlaceholderColor3", C.DimmedText)
	local stroke = Instance.new("UIStroke")
	stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
	stroke.Parent = t
	theme(stroke, "Color", C.InputFieldBorder)
	Ui.corner(t)
	local p = Instance.new("UIPadding")
	p.PaddingLeft = UDim.new(0, 6)
	p.PaddingRight = UDim.new(0, 6)
	p.Parent = t
	t.Parent = parent
	return t
end

-- A two-way toggle (e.g. My account / Group). Returns the frame and a setter.
function Ui.segmented(parent: Instance, options: { string }, onChange: (number) -> ()): (Frame, (number) -> ())
	local row = Ui.row(parent)
	local buttons: { TextButton } = {}
	local function select(index: number)
		local t = settings().Studio.Theme :: StudioTheme
		for i, b in buttons do
			local on = i == index
			b.BackgroundColor3 = t:GetColor(if on then C.DialogMainButton else C.Button)
			b.TextColor3 = t:GetColor(if on then C.DialogMainButtonText else C.ButtonText)
		end
	end
	for i, text in options do
		local b = Ui.button(row, text, false, UDim.new(1 / #options, -6))
		table.insert(buttons, b)
		b.Activated:Connect(function()
			select(i)
			onChange(i)
		end)
	end
	return row, select
end

function Ui.progress(parent: Instance): (Frame, (number) -> ())
	local bar = Instance.new("Frame")
	bar.Size = UDim2.new(1, 0, 0, 6)
	bar.BorderSizePixel = 0
	bar.LayoutOrder = nextOrder()
	theme(bar, "BackgroundColor3", C.InputFieldBackground)
	Ui.corner(bar, 3)
	local fill = Instance.new("Frame")
	fill.Size = UDim2.fromScale(0, 1)
	fill.BorderSizePixel = 0
	theme(fill, "BackgroundColor3", C.DialogMainButton)
	Ui.corner(fill, 3)
	fill.Parent = bar
	bar.Parent = parent
	return bar, function(fraction: number)
		fill.Size = UDim2.fromScale(math.clamp(fraction, 0, 1), 1)
	end
end

-- Colours for result rows.
Ui.GOOD = Color3.fromRGB(63, 191, 127)
Ui.BAD = Color3.fromRGB(255, 107, 107)

return Ui
