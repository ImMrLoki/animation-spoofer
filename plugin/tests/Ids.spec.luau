local T = require("./T")
local Ids = require("../src/Core/Ids")

local cases, test = T.suite()

test("parseAnimationId accepts the usual forms", function()
	T.eq(Ids.parseAnimationId("rbxassetid://507771019"), "507771019")
	T.eq(Ids.parseAnimationId("  RbxAssetId://507771019 "), "507771019")
	T.eq(Ids.parseAnimationId("507771019"), "507771019")
	T.eq(Ids.parseAnimationId("http://www.roblox.com/asset/?id=507771019"), "507771019")
	T.eq(Ids.parseAnimationId("https://www.roblox.com/asset?id=507771019"), "507771019")
	T.eq(Ids.parseAnimationId("https://assetdelivery.roblox.com/v1/asset/?id=507771019&version=2"), "507771019")
end)

test("parseAnimationId rejects other things", function()
	T.eq(Ids.parseAnimationId(""), nil)
	T.eq(Ids.parseAnimationId("rbxasset://textures/x.png"), nil)
	T.eq(Ids.parseAnimationId("rbxassetid://12abc"), nil)
	T.eq(Ids.parseAnimationId("https://evil.example/asset?id=123"), nil)
	T.eq(Ids.parseAnimationId("rbxassetid://0"), nil)
	T.eq(Ids.parseAnimationId("rbxassetid://12345678901234567890"), nil)
end)

test("scan finds url ids always and bare ids only when asked", function()
	local src = [[
local A = "rbxassetid://111"
local B = "http://www.roblox.com/asset/?id=2222"
local C = 507771019
local D = { Run = 913376220, Walk = "913402848" }
]]
	T.list(Ids.scan(src, false), { "111", "2222" }, "url only")
	T.list(Ids.scan(src, true), { "111", "2222", "507771019", "913376220", "913402848" }, "with bare")
end)

test("scan ignores numbers that are not ids", function()
	local src = [[
local speed = 16
local big = 1000000 -- 7 digits but fine, counted
local pi = 3.14159265358
local frac = 0.123456789
local hex = 0x12345678
local name = abc12345678
local exp = 1e12345678
local leading = 0012345678
local tooLong = 12345678901234567890
local v = Vector3.new(1234567.5, 0, 0)
]]
	T.list(Ids.scan(src, true), { "1000000" })
end)

test("scan dedupes and keeps first-seen order", function()
	T.list(Ids.scan("rbxassetid://5 rbxassetid://3 rbxassetid://5", false), { "5", "3" })
end)

test("replace swaps only mapped ids, whole numbers only", function()
	local src = 'a = "rbxassetid://123"; b = "rbxassetid://1234"; c = 12345678; d = 123456789; e = "rbxassetid://123"'
	local map = { ["123"] = "999", ["12345678"] = "87654321" }
	local out, n = Ids.replace(src, map, true)
	T.eq(out, 'a = "rbxassetid://999"; b = "rbxassetid://1234"; c = 87654321; d = 123456789; e = "rbxassetid://999"')
	T.eq(n, 3, "count")
end)

test("replace leaves bare numbers alone unless asked", function()
	local src = 'x = 12345678; y = "rbxassetid://12345678"'
	local out, n = Ids.replace(src, { ["12345678"] = "55555555" }, false)
	T.eq(out, 'x = 12345678; y = "rbxassetid://55555555"')
	T.eq(n, 1)
end)

test("replace with nothing to do returns the same text", function()
	local src = "print('hello')"
	local out, n = Ids.replace(src, { ["1"] = "2" }, true)
	T.eq(out, src)
	T.eq(n, 0)
end)

test("formatAnimationId", function()
	T.eq(Ids.formatAnimationId("42"), "rbxassetid://42")
end)

return cases
