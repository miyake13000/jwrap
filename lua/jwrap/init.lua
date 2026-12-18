-- jwrap.nvim: wraps Japanese e-mail text to a fixed width (the Neovim side of docs/requirements.md)
--
-- All formatting is done by the backend (jwrap-nvim). This file holds what is specific to
-- Neovim (key mappings, autocommands, undo, display settings) and applies the backend's
-- results to the buffer.

local M = {}

local defaults = {
  -- Backend executable. If nil, use target/release/jwrap-nvim in the plugin, then jwrap-nvim on PATH
  cmd = nil,
  -- Maximum line width. Override per buffer with :JwrapEnable width=N
  width = 70,
  -- Hanging punctuation at the end of lines: "over" | "off"
  hang = "over",
  -- Width of East Asian ambiguous characters: 1 | 2
  ambiwidth = 2,
  -- Config file (JSON), the same format as `jwrap --config`. Its width/hang/ambiwidth override the values above
  config_file = nil,
  -- Filetypes to enable jwrap in automatically (e.g. { "mail" }). If empty, use :JwrapEnable
  filetypes = {},
  -- O2: <CR> in insert mode breaks the line and reflows the rest
  auto_reflow_on_newline = true,
  -- O3: reflow from the cursor line to the end of the paragraph after each insert-mode change
  auto_wrap = true,
  -- Also reflow after normal-mode changes (x, dw, r, p, J, ...); not on undo/redo
  auto_reflow_normal = true,
  -- Show colorcolumn at the width
  colorcolumn = true,
  -- While in a buffer where jwrap is enabled, display ambiguous characters (○ ※ … and so on) as width 2
  -- (setcellwidths; Nerd Font icons and box drawing are left alone). The terminal must draw them at that width too
  cellwidths = false,
  -- O4: run lint automatically
  lint = true,
  lint_events = { "BufWritePost", "TextYankPost" },
}

M.opts = vim.deepcopy(defaults)

local ns = vim.api.nvim_create_namespace("jwrap")

local function notify(msg, level)
  vim.notify("jwrap: " .. msg, level or vim.log.levels.ERROR)
end

local function plugin_root()
  local src = debug.getinfo(1, "S").source:sub(2)
  return vim.fn.fnamemodify(src, ":p:h:h:h")
end

local warned_missing = false
local function find_cmd()
  if M.opts.cmd then
    return M.opts.cmd
  end
  local bin = plugin_root() .. "/target/release/jwrap-nvim"
  if vim.uv.fs_stat(bin) then
    return bin
  end
  if vim.fn.executable("jwrap-nvim") == 1 then
    return "jwrap-nvim"
  end
  if not warned_missing then
    warned_missing = true
    notify("backend not found; run `cargo build --release -p jwrap-nvim` in the plugin directory")
  end
  return nil
end

--- Reads width/hang/ambiwidth from the config file (the same JSON file the jwrap command reads).
--- The backend reads the rest of the file (markers, kinsoku characters) through --config.
local function rules_from_file(path)
  local ok, lines = pcall(vim.fn.readfile, path)
  if not ok then
    notify("cannot read config file " .. path)
    return {}
  end
  local ok2, data = pcall(vim.json.decode, table.concat(lines, "\n"))
  if not ok2 or type(data) ~= "table" then
    notify("invalid config file " .. path .. ": " .. tostring(data))
    return {}
  end
  local rules = {}
  if type(data.width) == "number" then
    rules.width = data.width
  end
  if data.hang == "over" or data.hang == "off" then
    rules.hang = data.hang
  end
  if data.ambiwidth == 1 or data.ambiwidth == 2 then
    rules.ambiwidth = data.ambiwidth
  end
  return rules
end

--- The rule values for a buffer, in order of precedence:
--- buffer variables (set by :JwrapEnable arguments) > the config file > setup() options > defaults.
--- A buffer's config file (vim.b.jwrap_config_file) replaces the one given to setup().
local function compute_rules(bufnr)
  local b = vim.b[bufnr]
  local r = { width = M.opts.width, hang = M.opts.hang, ambiwidth = M.opts.ambiwidth }
  local file = b.jwrap_config_file or M.opts.config_file
  if file then
    r.config_file = vim.fn.expand(file)
    r = vim.tbl_extend("force", r, rules_from_file(r.config_file))
  end
  for _, k in ipairs({ "width", "hang", "ambiwidth" }) do
    if b["jwrap_" .. k] ~= nil then
      r[k] = b["jwrap_" .. k]
    end
  end
  return r
end

--- The rule values in effect: computed at :JwrapEnable for enabled buffers, on demand otherwise.
local function rules(bufnr)
  return vim.b[bufnr].jwrap_rules or compute_rules(bufnr)
end

--- Runs the backend and returns its JSON result, or nil on failure.
local function run(args, bufnr)
  local cmd = find_cmd()
  if not cmd then
    return nil
  end
  local argv = { cmd }
  for _, a in ipairs(args) do
    argv[#argv + 1] = tostring(a)
  end
  local r = rules(bufnr)
  vim.list_extend(argv, {
    "--width", tostring(r.width),
    "--hang", r.hang,
    "--ambiwidth", tostring(r.ambiwidth),
  })
  if r.config_file then
    vim.list_extend(argv, { "--config", r.config_file })
  end
  local lines = vim.api.nvim_buf_get_lines(bufnr, 0, -1, false)
  local ok, obj = pcall(vim.system, argv, { stdin = table.concat(lines, "\n") .. "\n", text = true })
  if not ok then
    notify(tostring(obj))
    return nil
  end
  local res = obj:wait()
  -- lint exits with 1 when it finds problems
  if res.code ~= 0 and res.code ~= 1 then
    notify(vim.trim(res.stderr or ""))
    return nil
  end
  local okj, decoded = pcall(vim.json.decode, res.stdout, { luanil = { object = true, array = true } })
  if not okj then
    notify("cannot parse backend output: " .. tostring(decoded))
    return nil
  end
  return decoded
end

--- Remembers the change tick so that jwrap's own edits do not trigger automatic formatting again
local function remember_tick(bufnr)
  vim.b[bufnr].jwrap_tick = vim.api.nvim_buf_get_changedtick(bufnr)
end

local function is_own_change(bufnr)
  return vim.b[bufnr].jwrap_tick == vim.api.nvim_buf_get_changedtick(bufnr)
end

--- Remembers the line before an edit (used to tell whether it ended with an automatic break)
local function record_prev(bufnr)
  if bufnr ~= vim.api.nvim_get_current_buf() then
    return
  end
  local lnum = vim.api.nvim_win_get_cursor(0)[1]
  vim.b[bufnr].jwrap_prev = {
    lnum = lnum,
    text = vim.api.nvim_buf_get_lines(bufnr, lnum - 1, lnum, false)[1] or "",
    tick = vim.api.nvim_buf_get_changedtick(bufnr),
  }
end

--- Updates the record only when the cursor moved without a change,
--- because in insert mode the cursor event arrives before the change event.
local function on_cursor_moved(bufnr)
  local prev = vim.b[bufnr].jwrap_prev
  if prev == nil or prev.tick == vim.api.nvim_buf_get_changedtick(bufnr) then
    record_prev(bufnr)
  end
end

--- Content of line lnum before the edit, or nil if unknown
local function prev_text(bufnr, lnum)
  local prev = vim.b[bufnr].jwrap_prev
  if prev and prev.lnum == lnum then
    return prev.text
  end
  return nil
end

--- Applies a formatting result to the buffer.
local function apply(bufnr, res, join_undo)
  if res.changed then
    if join_undo then
      pcall(vim.cmd, "undojoin")
    end
    vim.api.nvim_buf_set_lines(bufnr, res.start, res["end"], false, res.lines)
    remember_tick(bufnr)
  end
  if res.cursor and bufnr == vim.api.nvim_get_current_buf() then
    local n = vim.api.nvim_buf_line_count(bufnr)
    local line = math.min(res.cursor[1], n)
    pcall(vim.api.nvim_win_set_cursor, 0, { line, res.cursor[2] })
  end
end


-- ---------------------------------------------------------------------------
-- Operations

--- O1: formats a range (1-based, inclusive) or the whole buffer.
function M.format(bufnr, line1, line2)
  bufnr = bufnr or vim.api.nvim_get_current_buf()
  local pos = vim.api.nvim_win_get_cursor(0)
  local args = { "format", "--cursor", pos[1] .. ":" .. pos[2] }
  if line1 and line2 then
    vim.list_extend(args, { "--range", line1 .. ":" .. line2 })
  end
  local res = run(args, bufnr)
  if res then
    apply(bufnr, res)
  end
end

--- O2: reflows from the cursor line to the end of the paragraph.
function M.reflow(bufnr)
  bufnr = bufnr or vim.api.nvim_get_current_buf()
  local pos = vim.api.nvim_win_get_cursor(0)
  local res = run({ "reflow", "--line", pos[1], "--col", pos[2] }, bufnr)
  if res then
    apply(bufnr, res)
  end
end

--- O2: line break in insert mode.
function M.newline()
  if vim.fn.pumvisible() == 1 then
    vim.api.nvim_feedkeys(vim.keycode("<C-y>"), "n", false)
    return
  end
  local bufnr = vim.api.nvim_get_current_buf()
  local pos = vim.api.nvim_win_get_cursor(0)
  local res = run({ "newline", "--line", pos[1], "--col", pos[2] }, bufnr)
  if res then
    apply(bufnr, res)
  else
    vim.api.nvim_feedkeys(vim.keycode("<CR>"), "n", false)
  end
end

--- O3: called after each insert-mode change. Reflows from the cursor line to the end of the
--- paragraph when the line got too wide, or when a line that wrapped automatically got shorter.
function M.auto_wrap(bufnr)
  bufnr = bufnr or vim.api.nvim_get_current_buf()
  if is_own_change(bufnr) then
    return
  end
  local pos = vim.api.nvim_win_get_cursor(0)
  local args = { "wrap", "--line", pos[1], "--col", pos[2] }
  local before = prev_text(bufnr, pos[1])
  if before then
    vim.list_extend(args, { "--before", before })
  end
  local res = run(args, bufnr)
  if res and res.changed then
    apply(bufnr, res, true)
  end
  remember_tick(bufnr)
  record_prev(bufnr)
end

--- After a normal-mode change, reflows from the first changed line to the end of the paragraph.
function M.auto_reflow_normal(bufnr)
  bufnr = bufnr or vim.api.nvim_get_current_buf()
  if is_own_change(bufnr) then
    return
  end
  -- do nothing when only moving through undo history, so that redo keeps working
  local ut = vim.fn.undotree(bufnr)
  local last = vim.b[bufnr].jwrap_seq_last
  vim.b[bufnr].jwrap_seq_last = ut.seq_last
  if ut.seq_cur ~= ut.seq_last or (last ~= nil and ut.seq_last == last) then
    remember_tick(bufnr)
    record_prev(bufnr)
    return
  end
  local start = vim.api.nvim_buf_get_mark(bufnr, "[")[1]
  local n = vim.api.nvim_buf_line_count(bufnr)
  if start < 1 then
    start = vim.api.nvim_win_get_cursor(0)[1]
  end
  start = math.min(start, n)
  local pos = vim.api.nvim_win_get_cursor(0)
  local on_line = pos[1] == start
  local args = { "wrap", "--line", start, "--col", on_line and pos[2] or 0 }
  local before = prev_text(bufnr, start)
  if before then
    vim.list_extend(args, { "--before", before })
  end
  local res = run(args, bufnr)
  if res and not on_line then
    res.cursor = nil -- leave the cursor alone when it is on another line
  end
  if res and res.changed then
    -- join the user's change into the same undo block
    apply(bufnr, res, true)
    vim.b[bufnr].jwrap_seq_last = vim.fn.undotree(bufnr).seq_last
  end
  remember_tick(bufnr)
  record_prev(bufnr)
end

--- O5: right alignment of the selection, or of the text from the cursor to the end of the line.
function M.align(bufnr, use_visual)
  bufnr = bufnr or vim.api.nvim_get_current_buf()
  local line, col, end_col
  if use_visual then
    local s = vim.fn.getpos("'<")
    local e = vim.fn.getpos("'>")
    if s[2] ~= e[2] then
      notify("select text within a single line to align", vim.log.levels.WARN)
      return
    end
    line = s[2]
    col = s[3] - 1
    local text = vim.api.nvim_buf_get_lines(bufnr, line - 1, line, false)[1] or ""
    if e[3] >= #text then
      end_col = nil -- to the end of the line (including v_$)
    else
      end_col = e[3] + vim.str_utf_end(text, e[3])
    end
  else
    local pos = vim.api.nvim_win_get_cursor(0)
    line, col = pos[1], pos[2]
  end
  local args = { "align", "--line", line, "--col", col }
  if end_col then
    vim.list_extend(args, { "--end-col", end_col })
  end
  local res = run(args, bufnr)
  if res then
    apply(bufnr, res)
  end
end

--- O4: runs lint and shows the results as diagnostics.
function M.lint(bufnr)
  bufnr = bufnr or vim.api.nvim_get_current_buf()
  local res = run({ "lint" }, bufnr)
  if not res then
    return
  end
  local diags = {}
  for _, d in ipairs(res.diagnostics or {}) do
    diags[#diags + 1] = {
      lnum = d.line,
      col = d.col,
      end_col = d.end_col,
      severity = vim.diagnostic.severity.WARN,
      source = "jwrap",
      code = d.code,
      message = d.message,
    }
  end
  vim.diagnostic.set(ns, bufnr, diags)
end

--- formatexpr for gq.
function M.formatexpr()
  if vim.fn.mode():find("[iR]") then
    return 1 -- auto_wrap takes care of formatting while typing
  end
  local l1 = vim.v.lnum
  local l2 = l1 + vim.v.count - 1
  M.format(vim.api.nvim_get_current_buf(), l1, l2)
  return 0
end

-- ---------------------------------------------------------------------------
-- Display helpers (colorcolumn, ambiguous widths)

local function set_colorcolumn(bufnr)
  if not M.opts.colorcolumn then
    return
  end
  local r = rules(bufnr)
  local w = r.width
  local cc = tostring(w + 1)
  if r.hang == "over" then
    cc = cc .. "," .. tostring(w + 2) -- the two columns where punctuation may hang
  end
  for _, win in ipairs(vim.fn.win_findbuf(bufnr)) do
    vim.api.nvim_set_option_value("colorcolumn", cc, { scope = "local", win = win })
  end
end

local function reset_colorcolumn(bufnr)
  if not M.opts.colorcolumn then
    return
  end
  for _, win in ipairs(vim.fn.win_findbuf(bufnr)) do
    vim.api.nvim_set_option_value("colorcolumn", vim.go.colorcolumn, { scope = "local", win = win })
  end
end

local cw_ranges = nil -- cached result of `jwrap-nvim cellwidths`
local cw_saved = nil -- setcellwidths value before we changed it

--- Ranges whose display width is left unchanged:
--- - box drawing and block elements (U+2500-259F): window borders and indent guides
--- - private use areas (U+E000-F8FF, U+F0000-): Nerd Font icons; changing them breaks lualine and the like
local keep_width = { { 0x2500, 0x259F }, { 0xE000, 0xF8FF }, { 0xF0000, 0x10FFFF } }

--- Removes the keep_width ranges from ranges
local function without_kept(ranges)
  local out = {}
  for _, r in ipairs(ranges) do
    local pieces = { { r[1], r[2] } }
    for _, k in ipairs(keep_width) do
      local next_pieces = {}
      for _, p in ipairs(pieces) do
        if p[2] < k[1] or k[2] < p[1] then
          next_pieces[#next_pieces + 1] = p
        else
          if p[1] < k[1] then
            next_pieces[#next_pieces + 1] = { p[1], k[1] - 1 }
          end
          if k[2] < p[2] then
            next_pieces[#next_pieces + 1] = { k[2] + 1, p[2] }
          end
        end
      end
      pieces = next_pieces
    end
    vim.list_extend(out, pieces)
  end
  return out
end

--- Characters used in listchars/fillchars (left out: width 2 would make those options invalid)
local function chars_in_options()
  local used = {}
  for _, opt in ipairs({ "listchars", "fillchars", "showbreak" }) do
    local ok, wv = pcall(function()
      return vim.wo[opt]
    end)
    local v = vim.o[opt] .. (ok and wv or "")
    for _, cp in ipairs(vim.fn.str2list(v)) do
      used[cp] = true
    end
  end
  return used
end

local function cellwidths_apply()
  if not M.opts.cellwidths or cw_saved or rules(vim.api.nvim_get_current_buf()).ambiwidth ~= 2 then
    return
  end
  if not cw_ranges then
    local cmd = find_cmd()
    if not cmd then
      return
    end
    local res = vim.system({ cmd, "cellwidths" }, { text = true }):wait()
    local ok, d = pcall(vim.json.decode, res.stdout or "")
    if not ok or not d.ranges then
      notify("cannot get cellwidths from the backend")
      return
    end
    cw_ranges = without_kept(d.ranges)
  end
  local current = vim.fn.getcellwidths()
  local used = chars_in_options()
  local list = vim.deepcopy(current)
  for _, r in ipairs(cw_ranges) do
    local lo, hi = r[1], r[2]
    local clash = false
    for _, c in ipairs(current) do
      if lo <= c[2] and c[1] <= hi then
        clash = true -- ranges set by the user take precedence
        break
      end
    end
    if not clash then
      -- split the range around characters used in listchars and similar options
      local s = nil
      for cp = lo, hi + 1 do
        if cp <= hi and not used[cp] then
          s = s or cp
        elseif s then
          list[#list + 1] = { s, cp - 1, 2 }
          s = nil
        end
      end
    end
  end
  table.sort(list, function(a, b)
    return a[1] < b[1]
  end)
  local ok, err = pcall(vim.fn.setcellwidths, list)
  if ok then
    cw_saved = current
  else
    notify("setcellwidths failed: " .. tostring(err), vim.log.levels.WARN)
  end
end

local function cellwidths_restore()
  if cw_saved then
    pcall(vim.fn.setcellwidths, cw_saved)
    cw_saved = nil
  end
end

-- ---------------------------------------------------------------------------
-- Enabling in buffers

local function group_name(bufnr)
  return "jwrap_buf_" .. bufnr
end

local rule_keys = { "width", "hang", "ambiwidth", "config_file" }

--- Enables jwrap in a buffer. `args` (optional) sets rule values for this buffer only:
--- { width = 72, hang = "off", ambiwidth = 1, config_file = "..." }.
--- On a buffer that is already enabled, updates the values and re-reads the config file;
--- values given earlier are kept unless overridden.
function M.enable(bufnr, args)
  bufnr = (bufnr == nil or bufnr == 0) and vim.api.nvim_get_current_buf() or bufnr
  for k, v in pairs(args or {}) do
    vim.b[bufnr]["jwrap_" .. k] = v
  end
  vim.b[bufnr].jwrap_rules = compute_rules(bufnr)
  if vim.b[bufnr].jwrap_enabled then
    set_colorcolumn(bufnr)
    if M.opts.cellwidths and bufnr == vim.api.nvim_get_current_buf() then
      cellwidths_restore()
      cellwidths_apply()
    end
    return
  end
  vim.b[bufnr].jwrap_enabled = true

  -- avoid conflicts with Neovim's own automatic wrapping
  vim.bo[bufnr].textwidth = 0
  vim.bo[bufnr].wrapmargin = 0
  vim.bo[bufnr].formatexpr = "v:lua.require'jwrap'.formatexpr()"

  local group = vim.api.nvim_create_augroup(group_name(bufnr), { clear = true })
  if M.opts.auto_reflow_on_newline then
    vim.keymap.set("i", "<CR>", M.newline, { buffer = bufnr, desc = "jwrap: break the line and reflow the rest of the paragraph" })
  end
  remember_tick(bufnr)
  vim.b[bufnr].jwrap_seq_last = vim.fn.undotree(bufnr).seq_last
  record_prev(bufnr)
  vim.api.nvim_create_autocmd({ "CursorMoved", "CursorMovedI", "InsertEnter", "BufEnter" }, {
    group = group,
    buffer = bufnr,
    callback = function()
      on_cursor_moved(bufnr)
    end,
  })
  if M.opts.auto_reflow_normal then
    vim.api.nvim_create_autocmd("TextChanged", {
      group = group,
      buffer = bufnr,
      callback = function()
        M.auto_reflow_normal(bufnr)
      end,
    })
  end
  set_colorcolumn(bufnr)
  vim.api.nvim_create_autocmd("BufWinEnter", {
    group = group,
    buffer = bufnr,
    callback = function()
      set_colorcolumn(bufnr)
    end,
  })
  if M.opts.cellwidths then
    vim.api.nvim_create_autocmd({ "BufEnter", "WinEnter" }, {
      group = group,
      buffer = bufnr,
      callback = cellwidths_apply,
    })
    vim.api.nvim_create_autocmd({ "BufLeave", "WinLeave" }, {
      group = group,
      buffer = bufnr,
      callback = cellwidths_restore,
    })
    if bufnr == vim.api.nvim_get_current_buf() then
      cellwidths_apply()
    end
  end
  if M.opts.auto_wrap then
    vim.api.nvim_create_autocmd("TextChangedI", {
      group = group,
      buffer = bufnr,
      callback = function()
        M.auto_wrap(bufnr)
      end,
    })
  end
  if M.opts.lint then
    vim.api.nvim_create_autocmd(M.opts.lint_events, {
      group = group,
      buffer = bufnr,
      callback = function()
        M.lint(bufnr)
      end,
    })
  end
end

--- Disables jwrap in a buffer and forgets the values given to :JwrapEnable.
function M.disable(bufnr)
  bufnr = (bufnr == nil or bufnr == 0) and vim.api.nvim_get_current_buf() or bufnr
  if not vim.b[bufnr].jwrap_enabled then
    return
  end
  vim.b[bufnr].jwrap_enabled = false
  for _, k in ipairs(rule_keys) do
    vim.b[bufnr]["jwrap_" .. k] = nil
  end
  pcall(vim.api.nvim_del_augroup_by_name, group_name(bufnr))
  pcall(vim.keymap.del, "i", "<CR>", { buffer = bufnr })
  vim.bo[bufnr].formatexpr = ""
  vim.diagnostic.reset(ns, bufnr)
  reset_colorcolumn(bufnr)
  if bufnr == vim.api.nvim_get_current_buf() then
    cellwidths_restore()
  end
  vim.b[bufnr].jwrap_rules = nil
end

function M.setup(opts)
  -- All options are top-level; lists (filetypes and so on) are replaced, not merged element by element
  M.opts = vim.tbl_extend("force", vim.deepcopy(defaults), opts or {})
  local group = vim.api.nvim_create_augroup("jwrap", { clear = true })
  if #M.opts.filetypes > 0 then
    vim.api.nvim_create_autocmd("FileType", {
      group = group,
      pattern = M.opts.filetypes,
      callback = function(ev)
        M.enable(ev.buf)
      end,
    })
    -- buffers that are already open
    for _, b in ipairs(vim.api.nvim_list_bufs()) do
      if vim.api.nvim_buf_is_loaded(b) and vim.tbl_contains(M.opts.filetypes, vim.bo[b].filetype) then
        M.enable(b)
      end
    end
  end
end

--- Parses :JwrapEnable arguments ("width=72 hang=off ..."). Returns a table, or nil and an error.
function M.parse_args(fargs)
  local out = {}
  for _, a in ipairs(fargs) do
    local k, v = a:match("^(%w+)=(.*)$")
    if k == "width" and tonumber(v) and tonumber(v) >= 1 and math.floor(tonumber(v)) == tonumber(v) then
      out.width = tonumber(v)
    elseif k == "hang" and (v == "over" or v == "off") then
      out.hang = v
    elseif k == "ambiwidth" and (v == "1" or v == "2") then
      out.ambiwidth = tonumber(v)
    elseif k == "config" and v ~= "" then
      out.config_file = vim.fn.expand(v)
    else
      return nil, "invalid argument: " .. a .. " (expected width=N, hang=over|off, ambiwidth=1|2, config=FILE)"
    end
  end
  return out
end

--- Completion for :JwrapEnable arguments.
function M.complete_args(arglead)
  local key, val = arglead:match("^(%w+)=(.*)$")
  local items
  if key == "hang" then
    items = { "hang=over", "hang=off" }
  elseif key == "ambiwidth" then
    items = { "ambiwidth=1", "ambiwidth=2" }
  elseif key == "config" then
    return vim.tbl_map(function(f)
      return "config=" .. f
    end, vim.fn.getcompletion(val, "file"))
  elseif key then
    return {}
  else
    items = { "width=", "hang=", "ambiwidth=", "config=" }
  end
  return vim.tbl_filter(function(i)
    return vim.startswith(i, arglead)
  end, items)
end

return M
