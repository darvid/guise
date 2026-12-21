import { execFile } from "node:child_process"
import { promisify } from "node:util"

export default {
  id: "guise.claude-agent",
  async setup(ctx) {
    const id = "claude-agent"
    let settings
    try {
      const { stdout } = await promisify(execFile)(GUISE_EXECUTABLE, ["opencode"], {
        cwd: ctx.location.directory,
        timeout: 5000,
      })
      settings = JSON.parse(stdout)
    } catch (error) {
      // An untrusted project or disabled tool must not inherit the server login.
      console.error("Guise: Claude Agent unavailable:", error.message)
      await ctx.provider.transform(editor => editor.remove(id))
      return
    }
    if (!settings.configDir) return
    await ctx.provider.transform(editor => {
      if (!editor.get(id)) return
      editor.update(id, provider => {
        provider.settings = { ...provider.settings, configDir: settings.configDir }
      })
    })
  },
}
