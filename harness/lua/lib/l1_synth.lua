-- Building blocks of the L1 synthetic corpus (PLAN M2-04, docs/design/crosscheck.md §8.4):
-- `local l1_synth = require("lib.l1_synth")`. Requiring it creates no globals.
--
--   instance(pattern, first)  a string the pattern matches: one byte per required item, none per
--                             optional one, each the first byte of `first`, then of BYTES, that
--                             the item matches; nil when the pattern has `%b`, `%f` or a back
--                             reference
--   overlaps(list)            for each pair of patterns of `list` of equal length, the strings
--                             on which both match from the same start, as { kind, text, patterns }:
--                             kind `full` for any string both match wholly (a possible full tie
--                             of PoB's scan, whatever `find` makes of that string), `patlen` for
--                             one that one matches wholly and the other, by `find`, up to a
--                             proper prefix; and the number of patterns left out as unsupported
--   cases(trace, encode)      the cases of a lib/l1_parse.lua trace, each with its candidates
--
-- A line's cases:
--   ambiguous         a scan has two candidates or more, one of them starting first
--   tie_index         a scan's first candidates share their start, one of them ends last
--   tie_patlen        a scan has a candidate at the best start with the best pattern's length that
--                     ends elsewhere
--   tie_end           a scan's first candidates share start and end, one pattern is longest
--   tie_full          a scan's first candidates share start, end and pattern length
--   retry_order1      order 1 answers without `extra`, and order 2 would answer otherwise
--   retry_order2      order 1 answers with `extra`, so PoB answers with order 2
--   unmatched_suffix  the answer has mods and an `extra`
--   no_match          the answer has no mod list
-- Only the scans PoB runs count: order 1's, and order 2's when it retries. A scan case's
-- candidates are those of the first scan that shows it; the others' those of the last scan of
-- the answering order.

local pob_value = require("lib.pob_value")

local sorted_keys = pob_value.sorted_keys

local l1_synth = {}

-- The bytes a lowered line may hold, no capitals, in order of preference: control bytes last.
local BYTES = { "x", "2", " " }
for _, range in ipairs({ { 33, 126 }, { 128, 255 }, { 0, 31 }, { 127, 127 } }) do
	for b = range[1], range[2] do
		local c = string.char(b)
		if not c:find("[A-Z2x]") then
			BYTES[#BYTES + 1] = c
		end
	end
end

local memo = {}
local function matches(item, char)
	local key = item .. "\0" .. char
	local hit = memo[key]
	if hit == nil then
		hit = char:find("^" .. item .. "$") ~= nil
		memo[key] = hit
	end
	return hit
end

-- The items of `pattern` as { item, quantifier }, the quantifier "" (once), "*" (any number) or
-- "?" (at most once): `+` is an item then the same item with `*`, `-` is `*`. Anchors and
-- captures are dropped. Nil for `%b`, `%f` and back references.
local function items(pattern)
	local out, i, n = {}, pattern:sub(1, 1) == "^" and 2 or 1, #pattern
	while i <= n do
		local c = pattern:sub(i, i)
		if c == "(" or c == ")" or (c == "$" and i == n) then
			i = i + 1
		else
			local j = i
			if c == "%" then
				if pattern:find("^[bf%d]", i + 1) then
					return nil
				end
				j = i + 1
			elseif c == "[" then
				j = pattern:find("]", i + (pattern:sub(i + 1, i + 1) == "^" and 3 or 2), true)
				while j and pattern:sub(j - 1, j - 1) == "%" and pattern:sub(j - 2, j - 2) ~= "%" do
					j = pattern:find("]", j + 1, true)
				end
				if not j then
					return nil
				end
			end
			local item, q = pattern:sub(i, j), pattern:sub(j + 1, j + 1)
			i = j + 1
			if q == "*" or q == "-" or q == "?" then
				out[#out + 1] = { item, q == "?" and "?" or "*" }
				i = i + 1
			else
				out[#out + 1] = { item, "" }
				if q == "+" then
					out[#out + 1] = { item, "*" }
					i = i + 1
				end
			end
		end
	end
	return out
end

function l1_synth.instance(pattern, first)
	local list = items(pattern)
	if not list then
		return nil
	end
	local out = {}
	for _, it in ipairs(list) do
		if it[2] == "" then
			local char
			for k = 1, #first + #BYTES do
				local c = k <= #first and first:sub(k, k) or BYTES[k - #first]
				if matches(it[1], c) then
					char = c
					break
				end
			end
			if not char then
				return nil
			end
			out[#out + 1] = char
		end
	end
	local text = table.concat(out)
	return text:find(pattern) and text or nil
end

-- The shortest string over BYTES, earlier bytes first, that `a` matches wholly and `b` matches
-- wholly (`tail` false) or up to a proper prefix (`tail` true); nil when there is none. A
-- breadth-first search over (item of a, item of b, phase): phase 0 both run, 1 b has ended, 2 a
-- has consumed a byte since.
local function overlap(a, b, tail)
	local na, nb = #a, #b
	local function key(i, j, phase)
		return (i * 4096 + j) * 4 + phase
	end
	local parent, queue, head = { [key(1, 1, 0)] = false }, { { 1, 1, 0 } }, 1
	while head <= #queue do
		local i, j, phase = queue[head][1], queue[head][2], queue[head][3]
		head = head + 1
		local from = key(i, j, phase)
		if i > na and (tail and phase == 2 or not tail and j > nb) then
			local out = {}
			while parent[from] do
				out[#out + 1] = parent[from][2]
				from = parent[from][1]
			end
			return table.concat(out):reverse()
		end
		local function push(i2, j2, phase2, char)
			local k = key(i2, j2, phase2)
			if parent[k] == nil then
				parent[k] = { from, char }
				queue[#queue + 1] = { i2, j2, phase2 }
			end
		end
		if i <= na and a[i][2] ~= "" then
			push(i + 1, j, phase)
		end
		if phase == 0 and j <= nb and b[j][2] ~= "" then
			push(i, j + 1, 0)
		end
		if phase == 0 and j > nb and tail then
			push(i, j, 1)
		end
		if i <= na then
			local next_i = a[i][2] == "*" and i or i + 1
			for _, c in ipairs(BYTES) do
				if matches(a[i][1], c) then
					if phase > 0 then
						push(next_i, j, 2, c)
					elseif j <= nb and matches(b[j][1], c) then
						push(next_i, b[j][2] == "*" and j or j + 1, 0, c)
					end
				end
			end
		end
	end
	return nil
end

function l1_synth.overlaps(list)
	local by_length, unsupported, found = {}, 0, {}
	for _, pattern in ipairs(sorted_keys(list)) do
		local parsed = items(pattern)
		if parsed then
			by_length[#pattern] = by_length[#pattern] or {}
			table.insert(by_length[#pattern], { pattern, parsed })
		else
			unsupported = unsupported + 1
		end
	end
	for _, length in ipairs(sorted_keys(by_length)) do
		local group = by_length[length]
		for x = 1, #group do
			local a = group[x]
			for y = x + 1, #group do
				local b = group[y]
				local text = overlap(a[2], b[2], false)
				if text then
					found[#found + 1] = { kind = "full", text = text, patterns = { a[1], b[1] } }
				end
				for _, try in ipairs({ { a, b }, { b, a } }) do
					text = overlap(try[1][2], try[2][2], true)
					local s1, e1, s2, e2
					if text then
						s1, e1 = text:find(a[1])
						s2, e2 = text:find(b[1])
					end
					if s1 and s1 == s2 then
						found[#found + 1] = {
							kind = e1 == e2 and "full" or "patlen", text = text, patterns = { a[1], b[1] },
						}
					end
				end
			end
		end
	end
	return found, unsupported
end

-- The cases one scan's candidates show.
local function scan_cases(found)
	local cases, top = {}, found[1]
	if #found < 2 then
		return cases
	end
	local at_start, at_end, longest = 0, 0, 0
	for _, c in ipairs(found) do
		if c.start == top.start then
			at_start = at_start + 1
			if c["end"] == top["end"] then
				at_end = at_end + 1
				longest = longest + (#c.pattern == #top.pattern and 1 or 0)
			elseif #c.pattern == #top.pattern then
				cases.tie_patlen = true
			end
		end
	end
	if at_start == 1 then
		cases.ambiguous = true
	elseif at_end == 1 then
		cases.tie_index = true
	elseif longest == 1 then
		cases.tie_end = true
	else
		cases.tie_full = true
	end
	return cases
end

function l1_synth.cases(trace, encode)
	local one, two = trace.orders[1], trace.orders[2]
	local cases = {}
	for _, order in ipairs(trace.retried and trace.orders or { one }) do
		for _, scan in ipairs(order.scans) do
			for case in next, scan_cases(scan.candidates) do
				cases[case] = cases[case] or scan.candidates
			end
		end
	end
	local answer = trace.retried and two or one
	local last = answer.scans[#answer.scans]
	local candidates = last and last.candidates or {}
	if answer.list == nil then
		cases.no_match = candidates
	elseif answer.extra and #answer.list > 0 then
		cases.unmatched_suffix = candidates
	end
	if trace.retried then
		cases.retry_order2 = candidates
	elseif one.list ~= nil and encode(one.list, one.extra) ~= encode(two.list, two.extra) then
		cases.retry_order1 = candidates
	end
	return cases
end

return l1_synth
