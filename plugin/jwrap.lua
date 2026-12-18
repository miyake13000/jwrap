if vim.g.loaded_jwrap then
  return
end
vim.g.loaded_jwrap = true

local function r()
  return require("jwrap")
end

vim.api.nvim_create_user_command("JwrapFormat", function(o)
  if o.range > 0 then
    r().format(0, o.line1, o.line2)
  else
    r().format(0)
  end
end, { range = true, desc = "jwrap: format the range (default: whole buffer)" })

vim.api.nvim_create_user_command("JwrapReflow", function()
  r().reflow(0)
end, { desc = "jwrap: reflow from the cursor line to the end of the paragraph" })

vim.api.nvim_create_user_command("JwrapAlign", function(o)
  r().align(0, o.range > 0)
end, { range = true, desc = "jwrap: right-align the selection (default: cursor to end of line)" })

vim.api.nvim_create_user_command("JwrapLint", function()
  r().lint(0)
end, { desc = "jwrap: check for over-width lines and kinsoku violations" })

vim.api.nvim_create_user_command("JwrapEnable", function(o)
  local args, err = r().parse_args(o.fargs)
  if not args then
    vim.notify("jwrap: " .. err, vim.log.levels.ERROR)
    return
  end
  r().enable(0, args)
end, {
  nargs = "*",
  complete = function(arglead)
    return r().complete_args(arglead)
  end,
  desc = "jwrap: enable automatic formatting in this buffer (width=N hang=over|off ambiwidth=1|2 config=FILE)",
})

vim.api.nvim_create_user_command("JwrapDisable", function()
  r().disable(0)
end, { desc = "jwrap: disable automatic formatting in this buffer" })
