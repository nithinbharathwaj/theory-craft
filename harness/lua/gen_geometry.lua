-- Tree geometry oracle (PLAN M4-02). Records the connectors PoB draws between the nodes of its
-- latest tree, as PassiveTreeClass builds them at load, and emits through lib/emit.lua under
-- .cache/harness/gen_geometry/:
--   edges.jsonl    one record per connected pair PoB draws, ascending by from, then to
--   summary.json   counts of edges, lines, arcs and mirrored arcs
--
-- A record is {"from","to","shape",…}: `from` is the node whose connections list the pair (the
-- connector's nodeId1) and `to` the other node. A straight connector has shape "line". An arc has
-- shape "arc" and the arguments PoB passes BuildArc for its primary quad: `orbit`, `centre`
-- ([x, y]), `angle` (where the arc starts, clockwise from up) and `arcAngle`; `mirrored` is true
-- when PoB adds a second, mirrored quad for an arc over 90 degrees, whose `arcAngle` is then
-- half the arc. The node positions are not here: dump_data records PoB's node x, y and angle.
--
-- Each pair of tree.connectors is built again by PoB's own BuildConnector, with BuildArc
-- recorded, and must give the quads PoB built at load.

-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:PassiveTree § connectors,
-- BuildConnector, BuildArc; Classes/PassiveTreeView.lua PassiveTreeViewClass:Draw
-- § renderConnector (isHideConnection, lines 811-817) @ 60e8e7c4b

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local latest = require("lib.latest_tree")

local format = string.format
local leaf, object = doc.leaf, doc.object

local OUT = ".cache/harness/gen_geometry/"

local tree = latest.tree
local summary = { edges = 0, lines = 0, arcs = 0, mirrored = 0 }

-- The quad types PoB built at load for each pair, by "from:to".
local pairs_built, order = {}, {}
local function drawn(connector)
	local node1, node2 = tree.nodes[connector.nodeId1], tree.nodes[connector.nodeId2]
	return not (node1.isHideConnection or node2.isHideConnection)
end
for _, connector in ipairs(tree.connectors) do
	if drawn(connector) then
		local key = format("%d:%d", connector.nodeId1, connector.nodeId2)
		if not pairs_built[key] then
			pairs_built[key] = { from = connector.nodeId1, to = connector.nodeId2, types = {} }
			order[#order + 1] = pairs_built[key]
		end
		local types = pairs_built[key].types
		types[#types + 1] = connector.type
	end
end
table.sort(order, function(a, b)
	if a.from ~= b.from then
		return a.from < b.from
	end
	return a.to < b.to
end)

-- The one connection of node `from` to node `to`.
local function connection(from, to)
	local found
	for _, c in ipairs(tree.nodes[from].connections) do
		if c.id == to then
			assert(not found, format("gen_geometry: node %d connects to %d twice", from, to))
			found = c
		end
	end
	return assert(found, format("gen_geometry: node %d does not connect to %d", from, to))
end

-- BuildArc, recording its arguments in `calls` before PoB draws the quad.
local calls
local build_arc = tree.BuildArc
tree.BuildArc = function(self, arcAngle, orbit, x, y, angle, connector, mirrored)
	calls[#calls + 1] = { arcAngle = arcAngle, orbit = orbit, x = x, y = y, angle = angle,
		mirrored = mirrored or false }
	return build_arc(self, arcAngle, orbit, x, y, angle, connector, mirrored)
end

-- The record of `pair`, built again and checked against the quads PoB built at load.
local function record(pair)
	calls = {}
	local built = tree:BuildConnector(tree.nodes[pair.from], tree.nodes[pair.to],
		connection(pair.from, pair.to))
	local id = format("%d:%d", pair.from, pair.to)
	assert(#built == #pair.types, "gen_geometry: quad count differs for " .. id)
	for i, quad in ipairs(built) do
		assert(quad.type == pair.types[i], "gen_geometry: quad type differs for " .. id)
	end
	summary.edges = summary.edges + 1
	local fields = { { "from", leaf(pair.from) }, { "to", leaf(pair.to) } }
	if #calls == 0 then
		summary.lines = summary.lines + 1
		fields[3] = { "shape", leaf("line") }
		return object(fields) .. "\n"
	end
	assert(#calls <= 2, "gen_geometry: more than two arcs for " .. id)
	local primary = calls[#calls]
	assert(not primary.mirrored, "gen_geometry: no primary arc for " .. id)
	local mirrored = #calls == 2
	if mirrored then
		local twin = calls[1]
		assert(twin.mirrored and twin.arcAngle == primary.arcAngle and twin.angle == primary.angle
			and twin.x == primary.x and twin.y == primary.y, "gen_geometry: odd mirror for " .. id)
		summary.mirrored = summary.mirrored + 1
	end
	summary.arcs = summary.arcs + 1
	fields[3] = { "shape", leaf("arc") }
	fields[4] = { "orbit", leaf(primary.orbit) }
	fields[5] = { "centre", "[" .. leaf(primary.x) .. "," .. leaf(primary.y) .. "]" }
	fields[6] = { "angle", leaf(primary.angle) }
	fields[7] = { "arcAngle", leaf(primary.arcAngle) }
	fields[8] = { "mirrored", leaf(mirrored) }
	return object(fields) .. "\n"
end

local lines = {}
for i, pair in ipairs(order) do
	lines[i] = record(pair)
end
tree.BuildArc = nil
emit.file(OUT .. "edges.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_geometry: %d edges: %d lines, %d arcs (%d mirrored)\n",
	summary.edges, summary.lines, summary.arcs, summary.mirrored))
