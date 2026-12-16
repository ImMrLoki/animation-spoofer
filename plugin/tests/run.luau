-- Runs the plugin's logic tests under Lune:  lune run plugin/tests/run
-- Exits non-zero if anything fails.

local process = require("@lune/process")

local specs = {
	require("./Ids.spec"),
	require("./ScanApply.spec"),
	require("./Syntax.spec"),
}

local passed, failed = 0, 0
for _, spec in specs do
	for _, case in spec do
		local ok, err = pcall(case.fn)
		if ok then
			passed += 1
		else
			failed += 1
			print(`FAIL  {case.name}\n      {err}`)
		end
	end
end
print(`{passed} passed, {failed} failed`)
process.exit(if failed == 0 then 0 else 1)
