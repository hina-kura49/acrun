-- Neovim integration for acrun.
--   require("acrun").setup()
-- Commands: :AcrunTest [args], :AcrunSubmit, :AcrunProblem, :AcrunNew <contest> [args]

local M = {}

local defaults = {
  -- Path to the acrun binary.
  cmd = "acrun",
  -- Keymaps (normal mode). Set to false to define none, or override each one.
  keymaps = {
    test = "<leader>at",
    submit = "<leader>as",
    problem = "<leader>ap",
  },
  -- Window used for test output.
  split = "botright 15split",
  -- The statement (problem.md) shown next to the solution.
  problem = {
    -- Open it automatically the first time a solution of a task is shown in a tab page.
    auto_open = true,
    -- Width of the statement window: a fraction of the editor width, or columns.
    width = 0.45,
  },
}

M.config = vim.deepcopy(defaults)

local function is_solution(buf)
  local name = vim.api.nvim_buf_get_name(buf)
  return name ~= "" and vim.bo[buf].buftype == "" and vim.fn.fnamemodify(name, ":t") ~= "problem.md"
end

--- The solution buffer: the current one, or, when the cursor is in the statement or
--- the test output, the previous window's or another window's in this tab page.
local function solution_buffer()
  local current = vim.api.nvim_get_current_buf()
  if is_solution(current) then
    return current
  end
  local previous = vim.fn.win_getid(vim.fn.winnr("#"))
  if previous ~= 0 and is_solution(vim.api.nvim_win_get_buf(previous)) then
    return vim.api.nvim_win_get_buf(previous)
  end
  for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    local buf = vim.api.nvim_win_get_buf(win)
    if is_solution(buf) then
      return buf
    end
  end
  return nil
end

local function current_file()
  local buf = solution_buffer()
  if not buf then
    vim.notify("acrun: open your solution file first", vim.log.levels.WARN)
    return nil
  end
  if vim.bo[buf].modified then
    vim.api.nvim_buf_call(buf, function()
      vim.cmd("write")
    end)
  end
  return vim.api.nvim_buf_get_name(buf)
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

--- problem.md of the task the file belongs to, if acrun created one.
local function problem_path(file)
  if file == "" then
    return nil
  end
  local dir = vim.fn.fnamemodify(file, ":p:h")
  local path = dir .. "/problem.md"
  if vim.fn.filereadable(path) == 1 and vim.fn.filereadable(dir .. "/.acrun.toml") == 1 then
    return path
  end
  return nil
end

local function problem_window(path)
  for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    if vim.api.nvim_buf_get_name(vim.api.nvim_win_get_buf(win)) == path then
      return win
    end
  end
  return nil
end

local function open_problem(path)
  local from = vim.api.nvim_get_current_win()
  local width = M.config.problem.width
  if width < 1 then
    width = math.floor(vim.o.columns * width)
  end
  -- The statement is text from the problem setter: do not apply `vim:` modelines in it.
  local modeline = vim.o.modeline
  vim.o.modeline = false
  local ok, err = pcall(vim.cmd, "rightbelow vertical " .. width .. "split " .. vim.fn.fnameescape(path))
  vim.o.modeline = modeline
  if not ok then
    vim.notify("acrun: " .. tostring(err), vim.log.levels.ERROR)
    return
  end
  vim.bo.modeline = false
  local win = vim.api.nvim_get_current_win()
  vim.bo.modifiable = false
  vim.bo.readonly = true
  vim.bo.bufhidden = "wipe"
  vim.wo[win].wrap = true
  vim.wo[win].linebreak = true
  vim.wo[win].number = false
  vim.wo[win].relativenumber = false
  vim.wo[win].signcolumn = "no"
  vim.wo[win].winfixwidth = true
  vim.keymap.set("n", "q", "<cmd>close<cr>", { buffer = true, nowait = true })
  vim.api.nvim_set_current_win(from)
end

--- Shows or hides the statement of the current task next to the solution.
function M.problem()
  local path = problem_path(vim.api.nvim_buf_get_name(0))
  if not path then
    vim.notify("acrun: no problem.md for this file (fetch it with `acrun new` or `acrun fetch`)", vim.log.levels.WARN)
    return
  end
  local win = problem_window(path)
  if win then
    vim.api.nvim_win_close(win, false)
  else
    open_problem(path)
  end
end

local function auto_open(args)
  local file = vim.api.nvim_buf_get_name(args.buf)
  if vim.fn.fnamemodify(file, ":t") == "problem.md" or vim.bo[args.buf].buftype ~= "" then
    return
  end
  local path = problem_path(file)
  if not path or problem_window(path) then
    return
  end
  -- Open each statement once per tab page, so closing it with q keeps it closed.
  local shown = vim.t.acrun_problems_shown or {}
  if shown[path] then
    return
  end
  shown[path] = true
  vim.t.acrun_problems_shown = shown
  open_problem(path)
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
  vim.api.nvim_create_user_command("AcrunProblem", function()
    M.problem()
  end, { desc = "acrun: show or hide the statement" })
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
    if keys.problem then
      vim.keymap.set("n", keys.problem, M.problem, { desc = "acrun: statement" })
    end
  end

  local group = vim.api.nvim_create_augroup("acrun", { clear = true })
  if M.config.problem.auto_open then
    vim.api.nvim_create_autocmd("BufWinEnter", {
      group = group,
      callback = function(args)
        -- Wait until the window layout settles (e.g. when opened from the command line).
        vim.schedule(function()
          if vim.api.nvim_buf_is_valid(args.buf) and vim.api.nvim_get_current_buf() == args.buf then
            auto_open(args)
          end
        end)
      end,
    })
  end
end

return M
