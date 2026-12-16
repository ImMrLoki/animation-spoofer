-- Compiles every plugin source file, so a syntax error fails the tests even in
-- files that need Studio to run.
local fs = require("@lune/fs")
local luau = require("@lune/luau")
local T = require("./T")

local cases, test = T.suite()

local function walk(dir: string, out: { string })
	for _, name in fs.readDir(dir) do
		local path = dir .. "/" .. name
		if fs.isDir(path) then
			walk(path, out)
		elseif string.find(name, "%.luau$") then
			table.insert(out, path)
		end
	end
	return out
end

test("every plugin file compiles", function()
	local files = walk("plugin/src", {})
	assert(#files >= 5, "expected the plugin sources under plugin/src (run from the repo root)")
	for _, path in files do
		local ok, err = pcall(luau.compile, fs.readFile(path))
		if not ok then
			error(path .. ": " .. tostring(err))
		end
	end
end)

return cases
