--!strict
-- Animation Spoofer, Studio plugin.
-- Free and open source (GPL-3.0). Based on Asset-Reuploader by kartFr
-- (https://github.com/kartFr/Asset-Reuploader).
--
-- 1. Scan the place for animation ids (Animation objects and scripts).
-- 2. Send them to the Animation Spoofer app on this PC (127.0.0.1).
-- 3. The app reuploads them under your account or group and returns old -> new.
-- 4. Put the new ids in place, as one undoable change.
-- This plugin never sees your API key or cookie.

local ChangeHistoryService = game:GetService("ChangeHistoryService")
local ScriptEditorService = game:GetService("ScriptEditorService")

local Scanner = require(script.Core.Scanner)
local Applier = require(script.Core.Applier)
local Net = require(script.Net)
local Ui = require(script.Ui)

local VERSION = "0.1.0"
local SETTINGS_KEY = "AnimationSpoofer.v1"
local MAX_ROWS = 300

---------------------------------------------------------------------------
-- Settings (kept in plugin settings, nothing secret)
---------------------------------------------------------------------------

type Settings = {
	port: number,
	targetKind: string,
	groupId: string,
	placeId: string,
	includeBare: boolean,
}

local cfg: Settings = { port = 38074, targetKind = "user", groupId = "", placeId = "", includeBare = true }
do
	local saved = plugin:GetSetting(SETTINGS_KEY)
	if type(saved) == "table" then
		for key, value in saved do
			if (cfg :: any)[key] ~= nil and type(value) == type((cfg :: any)[key]) then
				(cfg :: any)[key] = value
			end
		end
	end
end
local function saveSettings()
	plugin:SetSetting(SETTINGS_KEY, cfg)
end

---------------------------------------------------------------------------
-- Studio hooks for the Applier
---------------------------------------------------------------------------

local function getSource(inst: Instance): string
	local ok, source = pcall(function()
		return ScriptEditorService:GetEditorSource(inst :: any)
	end)
	if ok and type(source) == "string" then
		return source
	end
	return (inst :: any).Source
end

local function setSource(inst: Instance, value: string)
	local document = nil
	pcall(function()
		document = ScriptEditorService:FindScriptDocument(inst :: any)
	end)
	if document then
		ScriptEditorService:UpdateSourceAsync(inst :: any, function()
			return value
		end)
	else
		(inst :: any).Source = value
	end
end

local deps: Applier.Deps = {
	getSource = getSource,
	setSource = setSource,
	beginRecording = function(name: string)
		local ok, id = pcall(function()
			return ChangeHistoryService:TryBeginRecording(name, name)
		end)
		return if ok then id else nil
	end,
	finishRecording = function(id: any)
		if id then
			ChangeHistoryService:FinishRecording(id, Enum.FinishRecordingOperation.Commit)
		end
	end,
	canUndo = function()
		return (ChangeHistoryService :: any):GetCanUndo()
	end,
	undo = function()
		ChangeHistoryService:Undo()
	end,
}

---------------------------------------------------------------------------
-- Widget
---------------------------------------------------------------------------

local toolbar = plugin:CreateToolbar("Animation Spoofer")
local toggleButton = toolbar:CreateButton(
	"AnimationSpoofer",
	"Find the animation ids in this place and reupload them to your account or group",
	"",
	"Animation Spoofer"
)
toggleButton.ClickableWhenViewportHidden = true

local widgetInfo = DockWidgetPluginGuiInfo.new(Enum.InitialDockState.Right, false, false, 360, 620, 300, 380)
local widget: DockWidgetPluginGui
do
	local ok, result = pcall(function()
		return (plugin :: any):CreateDockWidgetPluginGuiAsync("AnimationSpooferWidget", widgetInfo)
	end)
	widget = if ok and result then result else plugin:CreateDockWidgetPluginGui("AnimationSpooferWidget", widgetInfo)
end
widget.Title = "Animation Spoofer"
widget.Name = "AnimationSpoofer"

local page = Ui.page(widget)

-- App status
local appSection = Ui.section(page, "App")
local appStatus = Ui.label(appSection, "Not checked yet.")
local checkRow = Ui.row(appSection)
local checkButton = Ui.button(checkRow, "Check app", false, UDim.new(0.5, -3))
local portBox = Ui.textbox(checkRow, "Port", UDim.new(0.5, -3))
portBox.Text = tostring(cfg.port)

-- 1. Scan
local scanSection = Ui.section(page, "1. Scan")
local scanRow = Ui.row(scanSection)
local scanButton = Ui.button(scanRow, "Scan this place", false, UDim.new(0.5, -3))
local scanSelectedButton = Ui.button(scanRow, "Scan selected", false, UDim.new(0.5, -3))
local scanLabel = Ui.label(scanSection, "Not scanned yet.", { dim = true })
local bareButton = Ui.button(scanSection, "")
local function updateBareText()
	bareButton.Text = if cfg.includeBare
		then "Plain numbers in scripts: included"
		else "Plain numbers in scripts: ignored"
end
updateBareText()

-- 2. Upload to
local targetSection = Ui.section(page, "2. Upload to")
local groupBox: TextBox
local _, selectTarget = Ui.segmented(targetSection, { "My account", "Group" }, function(index: number)
	cfg.targetKind = if index == 2 then "group" else "user"
	groupBox.Visible = index == 2
	saveSettings()
end)
groupBox = Ui.textbox(targetSection, "Group id")
groupBox.Text = cfg.groupId
Ui.label(
	targetSection,
	"Place id where the original animations are allowed to play. Roblox checks asset permission per experience. Leave empty to use this place.",
	{ dim = true, size = 13 }
)
local placeBox = Ui.textbox(targetSection, "Place id (default: this place)")
placeBox.Text = cfg.placeId

local function showTarget()
	local index = if cfg.targetKind == "group" then 2 else 1
	selectTarget(index)
	groupBox.Visible = index == 2
end
showTarget()

-- 3. Spoof
local spoofSection = Ui.section(page, "3. Spoof")
local spoofButton = Ui.button(spoofSection, "Spoof", true)
local _, setProgress = Ui.progress(spoofSection)
local progressLabel = Ui.label(spoofSection, "", { dim = true, size = 13 })
local results = Instance.new("Frame")
results.BackgroundTransparency = 1
results.Size = UDim2.new(1, 0, 0, 0)
results.AutomaticSize = Enum.AutomaticSize.Y
results.LayoutOrder = Ui.nextOrder()
Ui.list(results, 2)
results.Parent = spoofSection
Ui.label(spoofSection, "Id map (click it, Ctrl+A, Ctrl+C):", { dim = true, size = 13 })
local mapBox = Ui.textbox(spoofSection, "Old -> new ids appear here after a spoof")
mapBox.TextEditable = false
mapBox.MultiLine = true
mapBox.TextWrapped = false
mapBox.TextYAlignment = Enum.TextYAlignment.Top
mapBox.Size = UDim2.new(1, 0, 0, 110)
mapBox.TextSize = 13
mapBox.FontFace = Font.new("rbxasset://fonts/families/RobotoMono.json")
local undoButton = Ui.button(spoofSection, "Undo last spoof")

-- Footer
Ui.label(
	page,
	`Animation Spoofer {VERSION}. Free and open source (GPL-3.0), based on Asset-Reuploader by kartFr. If you paid for this, you were scammed. Only reupload animations you have the right to use.`,
	{ dim = true, size = 12 }
)

---------------------------------------------------------------------------
-- Behaviour
---------------------------------------------------------------------------

local busy = false
local lastScan: Scanner.ScanResult? = nil
local scanPicks: { Instance }? = nil -- what the last scan covered: nil is the whole place, else the selection then
local lastScanBare = cfg.includeBare
local lastRecord: Applier.Record? = nil

local function setBusy(value: boolean)
	busy = value
	Ui.setEnabled(spoofButton, not value)
	Ui.setEnabled(scanButton, not value)
	Ui.setEnabled(scanSelectedButton, not value)
	Ui.setEnabled(undoButton, not value and lastRecord ~= nil)
end
setBusy(false)

local function clearResults()
	for _, child in results:GetChildren() do
		if child:IsA("TextLabel") then
			child:Destroy()
		end
	end
end

local function addResult(text: string, color: Color3?)
	local count = #results:GetChildren()
	if count > MAX_ROWS then
		return
	end
	local l = Ui.label(results, text, { size = 13 })
	if color then
		l.TextColor3 = color
	end
end

local function checkApp(): boolean
	local r = Net.request(cfg.port, "GET", "/plugin/status")
	if not r.ok then
		appStatus.Text = r.error or "Can't reach the app."
		appStatus.TextColor3 = Ui.BAD
		return false
	end
	local data = r.data
	if type(data) ~= "table" or data.app ~= "AnimationSpoofer" then
		appStatus.Text = "Something else is answering on that port."
		appStatus.TextColor3 = Ui.BAD
		return false
	end
	appStatus.Text = `App {data.version}: {data.message} (sign-in: {data.auth})`
	appStatus.TextColor3 = if data.ready then Ui.GOOD else Ui.BAD
	return data.ready == true
end

-- Scans what the last scan covered (the whole place, or the objects selected then) again.
local function scan()
	lastScanBare = cfg.includeBare
	local picks = scanPicks
	local live = {}
	if picks then
		for _, inst in picks do
			if inst.Parent then
				table.insert(live, inst) -- one deleted since is left out
			end
		end
	end
	local result = if picks
		then Scanner.scanSelection(live, lastScanBare, getSource)
		else Scanner.scan(game, lastScanBare, getSource)
	lastScan = result
	local where = if picks then `in {#live} selected object(s)` else "in this place"
	if #result.ids == 0 then
		scanLabel.Text = `No animation ids found {where}.`
	else
		scanLabel.Text = `Found {#result.ids} id(s) {where}: {result.animationCount} Animation object(s), ids in {result.scriptCount} script(s). Ids in scripts can also be sounds or images; the app skips anything that isn't an animation.`
	end
	spoofButton.Text = if #result.ids > 0 then `Spoof {#result.ids} id(s)` else "Spoof"
end

local function formatMap(map: { [string]: string }): string
	local keys = {}
	for old in map do
		table.insert(keys, old)
	end
	table.sort(keys)
	local lines = {}
	for _, old in keys do
		table.insert(lines, `{old} -> {map[old]}`)
	end
	return table.concat(lines, "\n")
end

local function spoof()
	if busy then
		return
	end
	setBusy(true)
	clearResults()
	setProgress(0)

	local ok, err = pcall(function()
		if not checkApp() then
			progressLabel.Text = "Fix the app status above first."
			return
		end
		if lastScan == nil or lastScanBare ~= cfg.includeBare then
			scan()
		end
		local scanned = lastScan :: Scanner.ScanResult
		if #scanned.ids == 0 then
			progressLabel.Text = "Nothing to spoof."
			return
		end

		local groupId = string.gsub(groupBox.Text, "%s", "")
		if cfg.targetKind == "group" and not string.match(groupId, "^%d+$") then
			progressLabel.Text = "Enter a group id."
			return
		end
		local placeId = string.gsub(placeBox.Text, "%s", "")
		if placeId == "" and game.PlaceId ~= 0 then
			placeId = tostring(game.PlaceId)
		end
		if placeId ~= "" and not string.match(placeId, "^%d+$") then
			progressLabel.Text = "The place id must be a number."
			return
		end

		local body = {
			ids = scanned.ids,
			target = { kind = cfg.targetKind, groupId = if cfg.targetKind == "group" then groupId else nil },
			placeIds = if placeId ~= "" then { placeId } else {},
			names = scanned.names,
		}
		progressLabel.Text = "Starting..."
		local started = Net.request(cfg.port, "POST", "/plugin/jobs", body)
		if not started.ok then
			progressLabel.Text = started.error or "The app refused the job."
			return
		end
		local jobId = started.data.jobId

		local job = nil
		local misses = 0
		while true do
			task.wait(0.75)
			local r = Net.request(cfg.port, "GET", `/plugin/jobs/{jobId}`)
			if r.ok and type(r.data) == "table" then
				misses = 0
				job = r.data
				local total = math.max(job.total, 1)
				setProgress(job.finished / total)
				progressLabel.Text = `{job.finished} / {job.total} checked`
				if job.state ~= "running" then
					break
				end
			else
				misses += 1
				if misses >= 10 then
					progressLabel.Text = "Lost contact with the app: " .. (r.error or "?")
					return
				end
			end
		end

		local done, failed, skipped = 0, 0, 0
		for _, item in job.results do
			if item.status == "done" then
				done += 1
				addResult(`{item.oldId} -> {item.newId}`, Ui.GOOD)
			elseif item.status == "skipped" then
				skipped += 1
				addResult(`{item.oldId} skipped: {item.message or ""}`, nil)
			else
				failed += 1
				addResult(`{item.oldId} failed: {item.message or ""}`, Ui.BAD)
			end
		end

		local map = job.map or {}
		mapBox.Text = formatMap(map)
		local summary = `{done} uploaded, {failed} failed, {skipped} skipped.`
		if done > 0 then
			local record = Applier.apply(scanned, map, lastScanBare, deps)
			lastRecord = record
			summary ..= ` Replaced {record.replacements} id(s) in {record.animations} Animation object(s) and {record.scripts} script(s).`
			for _, e in record.errors do
				addResult("Couldn't update " .. e, Ui.BAD)
			end
			lastScan = nil -- ids changed; rescan before the next spoof
		end
		progressLabel.Text = summary
	end)
	if not ok then
		progressLabel.Text = "Error: " .. tostring(err)
	end
	setBusy(false)
end

local function undo()
	local record = lastRecord
	if busy or record == nil then
		return
	end
	setBusy(true)
	local restored, skipped = Applier.undo(record, deps)
	lastRecord = nil
	lastScan = nil
	progressLabel.Text = if skipped > 0
		then `Undo: restored {restored}, left {skipped} alone (changed or deleted since the spoof).`
		else `Undo: restored {restored} change(s).`
	setBusy(false)
end

---------------------------------------------------------------------------
-- Wiring
---------------------------------------------------------------------------

toggleButton.Click:Connect(function()
	widget.Enabled = not widget.Enabled
end)
widget:GetPropertyChangedSignal("Enabled"):Connect(function()
	toggleButton:SetActive(widget.Enabled)
	if widget.Enabled and not busy then
		task.spawn(checkApp)
	end
end)
toggleButton:SetActive(widget.Enabled)

checkButton.Activated:Connect(function()
	task.spawn(checkApp)
end)
portBox.FocusLost:Connect(function()
	local n = tonumber(portBox.Text)
	if n and n >= 1024 and n <= 65535 and n == math.floor(n) then
		cfg.port = n
		saveSettings()
	end
	portBox.Text = tostring(cfg.port)
end)
scanButton.Activated:Connect(function()
	if not busy then
		scanPicks = nil
		scan()
	end
end)
scanSelectedButton.Activated:Connect(function()
	if busy then
		return
	end
	local picked = game:GetService("Selection"):Get()
	if #picked == 0 then
		scanLabel.Text = "Select one or more objects in the Explorer first (an Animation, a model, a folder, a script)."
		return
	end
	scanPicks = picked
	scan()
end)
bareButton.Activated:Connect(function()
	cfg.includeBare = not cfg.includeBare
	updateBareText()
	saveSettings()
	if lastScan and not busy then
		scan()
	end
end)
groupBox.FocusLost:Connect(function()
	cfg.groupId = (string.gsub(groupBox.Text, "%s", ""))
	saveSettings()
end)
placeBox.FocusLost:Connect(function()
	cfg.placeId = (string.gsub(placeBox.Text, "%s", ""))
	saveSettings()
end)
spoofButton.Activated:Connect(function()
	task.spawn(spoof)
end)
undoButton.Activated:Connect(function()
	task.spawn(undo)
end)

settings().Studio.ThemeChanged:Connect(function()
	Ui.applyTheme()
	showTarget()
	setBusy(busy)
end)

if widget.Enabled then
	task.spawn(checkApp)
end
