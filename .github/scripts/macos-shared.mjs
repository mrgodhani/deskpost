// What the macos-*.mjs scripts have in common. They run in the project folder.
import { spawn } from 'node:child_process'

export const RELEASE = 'target/universal-apple-darwin/release'
export const APP = 'Deskpost.app'
// Tauri packs every program of the package: the app, then the helper beside it.
export const HELPER = 'deskpost-mcp'
export const PROGRAMS = ['deskpost', HELPER]
export const LATER = 'Run the failed job again later. That repeats the signing but not the build.'

/** The version this run is for: that of the tag, or of package.json when there is no tag. */
export function releaseVersion(env, packageJson) {
  if (env.GITHUB_REF_TYPE === 'tag') return env.GITHUB_REF_NAME.replace(/^v/, '')
  return JSON.parse(packageJson).version
}

export function fileNames(version) {
  const name = `Deskpost_${version}_universal`
  return { image: `${name}.dmg`, unsigned: `${name}-unsigned.dmg`, archive: `${name}.app.tar.gz` }
}

/**
 * Runs a program to its end, also when it fails. With `show`, its output goes to
 * the log too. It is stopped together with everything it started
 * after `minutes`, or when this script is stopped. Then this throws, so that a
 * `finally` can clean up.
 */
export function run(command, args, { env = process.env, show = false, minutes } = {}) {
  return new Promise((resolve, reject) => {
    let child
    let stopped
    const stop = (reason) => {
      stopped ??= reason
      try {
        process.kill(-child.pid, 'SIGKILL')
      } catch (error) {
        if (error.code !== 'ESRCH') throw error
      }
    }
    const onSignal = (signal) => stop(`${command} was stopped by ${signal}.`)
    const signals = ['SIGINT', 'SIGTERM', 'SIGHUP']
    // Before the start: a signal right after it would otherwise end this script without cleaning up.
    for (const signal of signals) process.on(signal, onSignal)
    const tooLate = `${command} did not finish within ${minutes} minutes. ${LATER}`
    const timer = minutes && setTimeout(() => stop(tooLate), minutes * 60_000)
    const release = () => {
      clearTimeout(timer)
      for (const signal of signals) process.off(signal, onSignal)
    }

    const cannotStart = (error) => {
      release()
      reject(new Error(`Cannot start ${command}: ${error.message}`))
    }

    // A group of its own, because stopping only the program leaves its children running.
    try {
      child = spawn(command, args, { env, detached: true, stdio: ['ignore', 'pipe', 'pipe'] })
    } catch (error) {
      return cannotStart(error)
    }
    const printed = { stdout: '', stderr: '' }
    for (const name of ['stdout', 'stderr']) {
      child[name]?.setEncoding('utf8').on('data', (text) => {
        printed[name] += text
        if (show) process[name].write(text)
      })
    }

    child.on('error', cannotStart)
    child.on('close', (code, signal) => {
      release()
      if (stopped) reject(new Error(stopped))
      else resolve({ status: code ?? signal, ...printed })
    })
  })
}

const BUSY = /hdiutil: \w+ failed - Resource (busy|temporarily unavailable)/

/**
 * Runs `work` again when macOS was too busy for a disk image, which passes within
 * seconds. After any other failure, or the third time, its result is final.
 */
export async function unlessBusy(work) {
  for (const seconds of ['5', '20']) {
    const result = await work()
    const busy = BUSY.exec(result.stderr + result.stdout)
    if (result.status === 0 || !busy) return result
    console.log(`${busy[0]}. Trying again in ${seconds} seconds.`)
    await run('sleep', [seconds])
  }
  return work()
}

/** What a program said, in one line for a message. Apple's tools use both outputs for errors. */
export function said({ stdout, stderr }) {
  const text = `${stderr}\n${stdout}`.trim().replace(/\s*\n\s*/g, '; ')
  return text.slice(0, 500) || 'no message'
}

/** Runs a script. It fails if `work` throws or returns problems, and prints all of them. */
export async function main(work) {
  let problems
  try {
    problems = (await work()) ?? []
  } catch (error) {
    problems = [error.message]
  }
  for (const problem of problems) {
    // GitHub ends the message at a line break that is not written like this.
    const line = problem.replaceAll('%', '%25').replaceAll('\n', '%0A')
    console.error(process.env.CI ? `::error::${line}` : problem)
  }
  if (problems.length > 0) process.exitCode = 1
}
