-- Neovim integration for acrun.
--   require("acrun").setup()
-- Commands: :AcrunTest [args], :AcrunSubmit, :AcrunNew <contest> [args]

local M = {}

local defaults = {
  -- Path to the acrun binary.
  cmd = "acrun",
  -- Keymaps (normal mode). Set to false to define none, or override each one.
  keymaps = {
    test = "<leader>at",
    submit = "<leader>as",
  },
  -- Window used for test output.
  split = "botright 15split",
}

M.config = vim.deepcopy(defaults)

local function current_file()
  local file = vim.api.nvim_buf_get_name(0)
  if file == "" then
    vim.notify("acrun: the buffer has no file", vim.log.levels.WARN)
    return nil
  end
  if vim.bo.modified then
    vim.cmd("write")
  end
  return file
end

--- Runs the samples for the current file and shows the result in a terminal window.
function M.test(args)
  local file = current_file()
  if not file then
    return
  end
  local cmd = { M.config.cmd, "test", file }
  vim.list_extend(cmd, args or {})
  vim.cmd(M.config.split)
  vim.cmd("enew")
  local cwd = vim.fn.fnamemodify(file, ":h")
  if vim.fn.has("nvim-0.11") == 1 then
    vim.fn.jobstart(cmd, { term = true, cwd = cwd })
  else
    vim.fn.termopen(cmd, { cwd = cwd })
  end
  vim.bo.bufhidden = "wipe"
  -- Close the window with q once you have read the result.
  vim.keymap.set("n", "q", "<cmd>close<cr>", { buffer = true, nowait = true })
  vim.cmd("normal! G")
end

--- Copies the current file to the clipboard and opens the submit page.
function M.submit()
  local file = current_file()
  if not file then
    return
  end
  vim.system({ M.config.cmd, "submit", file }, { cwd = vim.fn.fnamemodify(file, ":h"), text = true }, function(res)
    vim.schedule(function()
      if res.code == 0 then
        vim.notify("acrun: copied the code; paste it on the submit page", vim.log.levels.INFO)
      else
        vim.notify("acrun: " .. vim.trim(res.stderr or ""), vim.log.levels.ERROR)
      end
    end)
  end)
end

--- Creates the task directories for a contest under the current working directory.
function M.new(args)
  local cmd = { M.config.cmd, "new" }
  vim.list_extend(cmd, args)
  vim.system(cmd, { text = true }, function(res)
    vim.schedule(function()
      local level = res.code == 0 and vim.log.levels.INFO or vim.log.levels.ERROR
      vim.notify("acrun:\n" .. vim.trim(res.stderr or ""), level)
    end)
  end)
end

function M.setup(opts)
  M.config = vim.tbl_deep_extend("force", vim.deepcopy(defaults), opts or {})

  vim.api.nvim_create_user_command("AcrunTest", function(o)
    M.test(o.fargs)
  end, { nargs = "*", desc = "acrun: run the samples" })
  vim.api.nvim_create_user_command("AcrunSubmit", function()
    M.submit()
  end, { desc = "acrun: copy the code and open the submit page" })
  vim.api.nvim_create_user_command("AcrunNew", function(o)
    M.new(o.fargs)
  end, { nargs = "+", desc = "acrun: create task directories for a contest" })

  local keys = M.config.keymaps
  if keys then
    if keys.test then
      vim.keymap.set("n", keys.test, M.test, { desc = "acrun: test" })
    end
    if keys.submit then
      vim.keymap.set("n", keys.submit, M.submit, { desc = "acrun: submit" })
    end
  end
end

return M
