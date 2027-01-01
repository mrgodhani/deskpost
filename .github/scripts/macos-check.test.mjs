// Run with: node --test .github/scripts/macos-check.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { chmodSync, cpSync, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import {
  architectureProblems,
  fileProblems,
  plistProblems,
  signatureProblems,
} from './macos-check.mjs'
import { fileNames } from './macos-shared.mjs'
import { project } from './testing/stand-ins.mjs'

const TEAM = 'ABCDE12345'
const { image: IMAGE, unsigned: UNSIGNED, archive: ARCHIVE } = fileNames('1.2.0')
const HELPER = 'Contents/MacOS/sortwren-mcp'

// What Apple's tools printed on macOS 27.2 for a notarised app and for one signed ad hoc.
const SIGNED = `Executable=/tmp/Sortwren.app/Contents/MacOS/sortwren
Identifier=app.sortwren.desktop
Format=app bundle with Mach-O universal (x86_64 arm64)
CodeDirectory v=20500 size=631 flags=0x10000(runtime) hashes=9+7 location=embedded
Signature size=8976
Authority=Developer ID Application: Example Ltd (${TEAM})
Authority=Developer ID Certification Authority
Authority=Apple Root CA
Timestamp=Mar 23, 2026 at 11:22:17 AM
Notarization Ticket=stapled
Info.plist entries=40
TeamIdentifier=${TEAM}
Runtime Version=26.0.0`
const AD_HOC = `Executable=/tmp/Sortwren.app/Contents/MacOS/sortwren
CodeDirectory v=20500 size=277 flags=0x2(adhoc) hashes=2+3 location=embedded
Signature=adhoc
TeamIdentifier=not set`
const plist = (version = '1.2.0', identifier = 'app.sortwren.desktop') => `<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>${identifier}</string>
	<key>CFBundleShortVersionString</key>
	<string>${version}</string>
	<key>CFBundleVersion</key>
	<string>${version}</string>
</dict>
</plist>`

/** Apple's tools, content with everything. `fault` is shell code that comes first. */
const programs = (fault) => {
  const tool = (body) => `tool=\${0##*/}\n${fault}\n${body}`
  return {
    codesign: tool(`case "$*" in
      *--entitlements*) echo 'Executable=/tmp/sortwren' >&2;;
      *-dvv*) cat "$project/signature" >&2;;
    esac`),
    spctl: tool(`printf '%s\\n' 'Sortwren: accepted' 'source=Notarized Developer ID' >&2`),
    sleep: '',
    stapler: tool('echo "The validate action worked!"'),
    lipo: tool('echo "x86_64 arm64"'),
    hdiutil: tool(`case $1 in
      attach) touch "$project/mounted"; cp -Rp "$project/image/." "$5";;
      detach) rm "$project/mounted";;
    esac`),
    // The tar of Ubuntu does not know this option of the one on a Mac.
    tar: tool(`[ "$(uname)" = Darwin ] && exec /usr/bin/tar "$@"
    for word; do shift
      case $word in --options | '!mac-ext') ;; *) set -- "$@" "$word";; esac
    done
    exec /usr/bin/tar "$@"`),
  }
}

/** The two finished files. `change` can alter the app before it goes into the archive. */
function finished(t, { fault = '', change, files = [IMAGE, ARCHIVE], team = TEAM } = {}) {
  const made = project(t, { programs: programs(fault) })
  const app = join(made.folder, 'image/Sortwren.app')
  made.write('image/Sortwren.app/Contents/Info.plist', plist())
  made.write('image/Sortwren.app/Contents/MacOS/sortwren', 'program', 0o755)
  chmodSync(join(app, 'Contents/MacOS/sortwren'), 0o755)
  made.write(`image/Sortwren.app/${HELPER}`, 'helper', 0o755)
  chmodSync(join(app, HELPER), 0o755)
  made.write('signature', SIGNED)
  for (const file of files) made.write(`out/${file}`, 'image')
  const archived = join(made.folder, 'archived')
  cpSync(app, join(archived, 'Sortwren.app'), { recursive: true })
  change?.({ image: app, archive: join(archived, 'Sortwren.app'), ...made })
  if (files.includes(ARCHIVE)) {
    const args = [
      '-czf',
      join(made.folder, 'out', ARCHIVE),
      '-C',
      archived,
      ...readdirSync(archived),
    ]
    const env = { ...process.env, COPYFILE_DISABLE: '1' }
    assert.equal(spawnSync('/usr/bin/tar', args, { env }).status, 0)
  }
  const { status, stdout, stderr } = made.run('macos-check.mjs', {
    args: files.map((file) => `out/${file}`),
    env: { APPLE_TEAM_ID: team },
  })
  assert.equal(existsSync(join(made.folder, 'mounted')), false, 'still mounted')
  assert.deepEqual(readdirSync(join(made.folder, 'tmp')), ['.keep'])
  return { status, stdout, problems: stderr.split('\n').filter(Boolean), calls: made.calls() }
}

/** Fails unless the only problems are these, each once and in this order. */
function assertOnly(problems, expected, message) {
  assert.equal(problems.length, expected.length, `${message}\n${problems.join('\n')}`)
  expected.forEach((pattern, index) => assert.match(problems[index], pattern, message))
}

test('passes two good files, after asking Apple’s tools about each of them', (t) => {
  const { status, stdout, problems, calls } = finished(t)
  assert.deepEqual(problems, [])
  assert.equal(status, 0)
  assert.match(stdout, /passed/)

  const asked = calls.map((call) => call.replaceAll(/\/\S*\/sortwren-\w+\//g, ''))
  for (const app of ['image/Sortwren.app', 'archive/Sortwren.app']) {
    for (const call of [
      `codesign --verify --deep --strict ${app}`,
      `codesign -dvv --architecture arm64 ${app}`,
      `codesign -dvv --architecture x86_64 ${app}`,
      `codesign -d --architecture arm64 --entitlements - ${app}`,
      `codesign -d --architecture x86_64 --entitlements - ${app}`,
      `lipo -archs ${app}/Contents/MacOS/sortwren`,
      `codesign -dvv --architecture arm64 ${app}/${HELPER}`,
      `codesign -dvv --architecture x86_64 ${app}/${HELPER}`,
      `codesign -d --architecture arm64 --entitlements - ${app}/${HELPER}`,
      `codesign -d --architecture x86_64 --entitlements - ${app}/${HELPER}`,
      `lipo -archs ${app}/${HELPER}`,
      `stapler validate ${app}`,
      `spctl --assess --type execute -vv ${app}`,
    ]) {
      assert.ok(asked.includes(call), call)
    }
  }
  for (const call of [
    `codesign --verify out/${IMAGE}`,
    `codesign -dvv out/${IMAGE}`,
    `stapler validate out/${IMAGE}`,
    `spctl -a -t open --context context:primary-signature -vv out/${IMAGE}`,
    `hdiutil attach -nobrowse -readonly -mountpoint image out/${IMAGE}`,
  ]) {
    assert.ok(asked.includes(call), call)
  }
})

test('refuses both apps when one of Apple’s tools does', (t) => {
  const says = (text, status = 0) => `{ echo '${text}' >&2; exit ${status}; }`
  const apps = ['app in the disk image', 'app in the update archive']
  for (const [call, answer, ...expected] of [
    ['codesign --verify', says('a sealed resource is missing', 1), 'sealed resource is missing'],
    ['stapler validate', says('does not have a ticket', 65), 'does not have a ticket'],
    ['spctl --assess', says('Sortwren.app: accepted'), 'Gatekeeper.*accepted'],
    ['spctl --assess', says('rejected; source=Unnotarized Developer ID', 3), 'Gatekeeper.*Unnot'],
    ['spctl --assess', "{ printf 'rejected\\nsource=Notarized Developer ID\\n'; exit 3; }", 'Gate'],
    ['lipo -archs', '{ echo arm64; exit; }', 'Built for arm64', 'sortwren-mcp: Built for arm64'],
  ]) {
    const fault = `case "$tool $*" in '${call}'*/Sortwren.app*) ${answer};; esac`
    const { status, problems } = finished(t, { fault })
    assert.equal(status, 1)
    assertOnly(
      problems,
      apps.flatMap((app) => expected.map((text) => new RegExp(`${app}: .*${text}`))),
      fault,
    )
  }
  for (const [option, answer, expected] of [
    ['-dvv', says(AD_HOC), ['team not set', 'hardened runtime', 'timestamp']],
    ['-d ', '{ echo com.apple.security.get-task-allow; exit; }', ['entitlements: .*get-task']],
    ['-d ', says('not signed at all', 1), ['entitlements.*not signed at all']],
  ]) {
    const fault = `case "$tool $*" in 'codesign ${option}'*/Sortwren.app) ${answer};; esac`
    const patterns = apps.flatMap((app) =>
      ['arm64', 'x86_64'].flatMap((arch) =>
        expected.map((text) => new RegExp(`${app} \\(${arch}\\): .*${text}`, 'i')),
      ),
    )
    assertOnly(finished(t, { fault }).problems, patterns, fault)
  }
})

test('refuses a helper that is not signed like the program, and names it', (t) => {
  const apps = ['app in the disk image', 'app in the update archive']
  for (const [option, answer, expected] of [
    ['-dvv', `{ echo '${AD_HOC}' >&2; exit; }`, ['team not set', 'hardened runtime', 'timestamp']],
    ['-d ', '{ echo com.apple.security.get-task-allow; exit; }', ['entitlements: .*get-task']],
    ['-d ', '{ echo "not signed at all" >&2; exit 1; }', ['entitlements.*not signed at all']],
  ]) {
    const fault = `case "$tool $*" in 'codesign ${option}'*/sortwren-mcp) ${answer};; esac`
    const patterns = apps.flatMap((app) =>
      ['arm64', 'x86_64'].flatMap((arch) =>
        expected.map(
          (text) => new RegExp(`${app} \\(${arch}\\): The helper sortwren-mcp: .*${text}`, 'i'),
        ),
      ),
    )
    const { status, problems } = finished(t, { fault })
    assert.equal(status, 1)
    assertOnly(problems, patterns, fault)
  }

  const one = finished(t, {
    fault: `case "$tool $*" in
      'lipo -archs'*/archive/Sortwren.app/${HELPER}) echo x86_64; exit;;
    esac`,
  })
  assertOnly(one.problems, [
    /^The app in the update archive: The helper sortwren-mcp: Built for x86_64, not for arm64 and/,
  ])
})

test('refuses an app without the helper, or with one that cannot start', (t) => {
  for (const [folder, where] of [
    ['image', 'app in the disk image'],
    ['archive', 'app in the update archive'],
  ]) {
    const gone = finished(t, { change: (made) => rmSync(join(made[folder], HELPER)) })
    assert.equal(gone.status, 1)
    assertOnly(
      gone.problems,
      [new RegExp(`^The ${where}: The helper sortwren-mcp is missing\\.$`), /not the same.*mcp/],
      folder,
    )
    // Nothing is asked about a file that is not there.
    const other = folder === 'image' ? 'archive' : 'image'
    const asked = gone.calls.filter((call) => call.endsWith('/sortwren-mcp'))
    assert.equal(asked.length, 5)
    for (const call of asked) assert.ok(call.endsWith(`/${other}/Sortwren.app/${HELPER}`), call)

    const { status, problems } = finished(t, {
      change: (made) => chmodSync(join(made[folder], HELPER), 0o644),
    })
    assert.equal(status, 1)
    // `diff` does not compare permissions, so the two apps still count as the same.
    const cannotStart = new RegExp(`^The ${where}: The helper sortwren-mcp is not executable\\.$`)
    assertOnly(problems, [cannotStart], folder)
  }
})

test('refuses any other file beside the two programs, and names it', (t) => {
  for (const [folder, where] of [
    ['image', 'app in the disk image'],
    ['archived', 'app in the update archive'],
  ]) {
    const { status, problems, calls } = finished(t, {
      change: ({ write }) => {
        for (const name of ['sortwren-new', 'another']) {
          write(`${folder}/Sortwren.app/Contents/MacOS/${name}`, 'program')
        }
      },
    })
    assert.equal(status, 1)
    const stranger = (name) =>
      new RegExp(
        `^The ${where}: ${name} does not belong beside the program\\. ` +
          'Expected: sortwren and sortwren-mcp\\.$',
      )
    assertOnly(problems, [stranger('another'), stranger('sortwren-new'), /not the same/], folder)
    // It is named, and nothing asks Apple's tools about it.
    assert.deepEqual(
      calls.filter((call) => /\/(another|sortwren-new)$/.test(call)),
      [],
    )
  }

  const unsigned = finished(t, {
    files: [UNSIGNED],
    team: '',
    change: (made) => made.write('image/Sortwren.app/Contents/MacOS/another', 'program'),
  })
  assert.equal(unsigned.status, 1)
  assertOnly(unsigned.problems, [/disk image: another does not belong beside the program\./])
})

test('says which app and which architecture is wrong', (t) => {
  const { problems } = finished(t, {
    fault: `case "$tool $*" in
      'codesign -dvv'*x86_64*/archive/Sortwren.app) echo '${AD_HOC}' >&2; exit;;
    esac`,
  })
  const where = /^The app in the update archive \(x86_64\): /
  assertOnly(problems, [where, where, where])
})

test('refuses the image itself when one of Apple’s tools does', (t) => {
  const image = `*out/${IMAGE}`
  for (const [call, answer, expected] of [
    ['codesign --verify', 'exit 1', [/^The disk image: .*signature/]],
    ['codesign -dvv', `{ echo '${AD_HOC}' >&2; exit; }`, [/image: .*team not set/, /timestamp/]],
    ['stapler validate', 'exit 65', [/^The disk image: .*ticket/]],
    ['spctl -a -t open', '{ echo accepted >&2; exit; }', [/^The disk image: .*Gatekeeper/]],
    ['hdiutil attach', '{ echo no mountable file systems >&2; exit 1; }', [/opened: no mountable/]],
  ]) {
    const fault = `case "$tool $*" in '${call}'${image}) ${answer};; esac`
    const { status, problems } = finished(t, { fault })
    assert.equal(status, 1)
    assertOnly(problems, expected, fault)
  }
})

test('opens the image again when macOS was busy', (t) => {
  const busy = 'echo "hdiutil: attach failed - Resource temporarily unavailable" >&2; exit 1'
  const once = `[ -e "$project/tried" ] || { touch "$project/tried"; ${busy}; }`
  const only = (fault) => `case "$tool $*" in 'hdiutil attach'*) ${fault};; esac`
  const { status, problems } = finished(t, { fault: only(once) })
  assert.deepEqual(problems, [])
  assert.equal(status, 0)
  assertOnly(finished(t, { fault: only(busy) }).problems, [/could not be opened: .*unavailable/])
})

test('refuses a wrong version, a wrong identifier and a program that cannot start', (t) => {
  for (const [folder, where] of [
    ['image', 'app in the disk image'],
    ['archive', 'app in the update archive'],
  ]) {
    const { problems } = finished(t, {
      change: (made) => {
        const path = folder === 'image' ? 'image' : 'archived'
        made.write(`${path}/Sortwren.app/Contents/Info.plist`, plist('1.1.0', 'com.example'))
        chmodSync(join(made[folder], 'Contents/MacOS/sortwren'), 0o644)
      },
    })
    const expected = ['executable', 'version 1.1.0', 'version 1.1.0', 'com.example']
    assertOnly(
      problems,
      [...expected.map((text) => new RegExp(`${where}: .*${text}`)), /not the same.*Info\.plist/],
      folder,
    )
  }
})

test('compares the two apps', (t) => {
  const { status, problems } = finished(t, {
    change: ({ write }) => write('archived/Sortwren.app/Contents/Resources/extra', 'x'),
  })
  assert.equal(status, 1)
  assertOnly(problems, [/not the same.*Resources/])
})

test('names an app, a program or an Info.plist that is missing', (t) => {
  const noApp = finished(t, {
    change: ({ image }) => rmSync(image, { recursive: true }),
  })
  assertOnly(noApp.problems, [/disk image: There is no Sortwren\.app/])

  const empty = finished(t, {
    change: ({ image, archive }) => {
      for (const app of [image, archive]) rmSync(join(app, 'Contents'), { recursive: true })
    },
    fault: `case "$tool $*" in lipo*) echo 'file not found' >&2; exit 1;; esac`,
  })
  assert.equal(empty.problems.filter((text) => /not executable/.test(text)).length, 2)
  assert.equal(empty.problems.filter((text) => /sortwren-mcp is missing/.test(text)).length, 2)
  assert.equal(empty.problems.filter((text) => /version missing/.test(text)).length, 4)
})

test('does not unpack an archive that would break the update', (t) => {
  const { status, problems, calls } = finished(t, {
    change: ({ write }) => write('archived/._Sortwren.app', 'x'),
  })
  assert.equal(status, 1)
  assertOnly(problems, [/"\._Sortwren\.app"/])
  assert.ok(!calls.some((call) => call.startsWith('tar -x')))
})

test('unpacks as the updater does, without the first part of each path', (t) => {
  const { calls } = finished(t)
  const unpack = calls.find((call) => call.startsWith('tar -x'))
  assert.match(unpack, /--strip-components 1 -C \S+\/archive\/Sortwren\.app$/)
  const fault = 'case "$tool $*" in "tar -x"*) echo damaged >&2; exit 1;; esac'
  assertOnly(finished(t, { fault }).problems, [/could not be unpacked: damaged/])
})

test('an unsigned image gets only the checks that need no certificate', (t) => {
  const good = finished(t, { files: [UNSIGNED], team: '' })
  assert.deepEqual(good.problems, [])
  assert.equal(good.status, 0)
  assert.deepEqual([...new Set(good.calls.map((call) => call.split(' ')[0]))], ['hdiutil', 'lipo'])
  const helper = /^lipo -archs \S+\/image\/Sortwren\.app\/Contents\/MacOS\/sortwren-mcp$/
  assert.ok(good.calls.some((call) => helper.test(call)))

  const { status, problems } = finished(t, {
    files: [UNSIGNED],
    fault: 'case $tool in lipo) echo arm64; exit;; esac',
    change: ({ image, write }) => {
      write('image/Sortwren.app/Contents/Info.plist', plist('1.1.0', 'com.example'))
      chmodSync(join(image, 'Contents/MacOS/sortwren'), 0o644)
    },
  })
  assert.equal(status, 1)
  assertOnly(problems, [
    /The program is not executable/,
    /: Built for arm64/,
    /helper sortwren-mcp: Built for arm64/,
    /1\.1\.0/,
    /1\.1\.0/,
    /com\.example/,
  ])

  const noHelper = finished(t, {
    files: [UNSIGNED],
    change: ({ image }) => rmSync(join(image, HELPER)),
  })
  assert.equal(noHelper.status, 1)
  assertOnly(noHelper.problems, [/disk image: The helper sortwren-mcp is missing\./])
})

test('lists the problems of all files at once, and still unmounts', (t) => {
  const { problems } = finished(t, {
    fault: 'case $tool in stapler) echo no ticket; exit 65;; esac',
  })
  assertOnly(problems, [/^The disk image: /, /in the disk image: /, /in the update archive: /])
})

test('unmounts after a crash, and keeps what it had found', (t) => {
  const { status, problems } = finished(t, {
    fault: 'case $tool in stapler) exit 65;; esac',
    change: ({ image }) => {
      rmSync(join(image, 'Contents/Info.plist'))
      mkdirSync(join(image, 'Contents/Info.plist'))
    },
  })
  assert.equal(status, 1)
  assertOnly(problems, [/^The disk image: .*ticket/, /EISDIR/])
})

test('uses force when the image is busy, and says so when that fails too', (t) => {
  const busy = 'case "$tool $*" in "hdiutil detach /"*) echo busy >&2; exit 16;; esac'
  assert.deepEqual(finished(t, { fault: busy }).problems, [])

  const made = project(t, {
    programs: programs('case "$tool $*" in "hdiutil detach"*) echo busy >&2; exit 16;; esac'),
  })
  made.write('image/Sortwren.app/Contents/Info.plist', plist())
  made.write('image/Sortwren.app/Contents/MacOS/sortwren', 'program', 0o755)
  made.write(`image/Sortwren.app/${HELPER}`, 'helper', 0o755)
  const { status, stderr } = made.run('macos-check.mjs', { args: [`out/${UNSIGNED}`] })
  assert.equal(status, 1)
  assert.match(stderr, /could not be unmounted.*busy/)
})

test('asks for the Team ID when the variable has none', (t) => {
  for (const team of ['', 'REPLACE ME']) {
    const { status, problems } = finished(t, { team })
    assert.equal(status, 1)
    assert.match(problems[0], /^Set APPLE_TEAM_ID/)
  }
})

test('takes the signed pair or one unsigned image, and nothing else', (t) => {
  const names = fileNames('1.2.0')
  const problems = (...files) => fileProblems(files, names)
  assert.deepEqual(problems(`out/${IMAGE}`, `out/${ARCHIVE}`), [])
  assert.deepEqual(problems(`out/${UNSIGNED}`), [])
  assertOnly(problems(IMAGE), [/app\.tar\.gz is missing/])
  assertOnly(problems(ARCHIVE), [/dmg is missing/])
  assertOnly(problems(), [/dmg is missing/, /app\.tar\.gz is missing/])
  assertOnly(problems(UNSIGNED, ARCHIVE), [/app\.tar\.gz does not belong/])
  assertOnly(problems(IMAGE, ARCHIVE, 'Sortwren_1.1.0_universal.dmg'), [/1\.1\.0.*not belong/])

  const { status, problems: found } = finished(t, { files: [IMAGE] })
  assert.equal(status, 1)
  assertOnly(found, [/app\.tar\.gz is missing/])
})

test('reads the team, the hardened runtime and the timestamp', () => {
  assert.deepEqual(signatureProblems(SIGNED, TEAM), [])
  assertOnly(signatureProblems(SIGNED, 'ZZZZZ99999'), [/team ABCDE12345, not ZZZZZ99999/])
  assertOnly(signatureProblems(AD_HOC, TEAM), [/team not set/, /runtime/, /timestamp/])
  assertOnly(signatureProblems('', TEAM), [/team none/, /runtime/, /timestamp/])
  const signedTime = SIGNED.replace('Timestamp=', 'Signed Time=')
  assertOnly(signatureProblems(signedTime, TEAM), [/timestamp/])
  assert.deepEqual(signatureProblems(SIGNED.replace('(runtime)', '(none)'), TEAM, false), [])
})

test('wants exactly two architectures, in any order', () => {
  assert.deepEqual(architectureProblems('x86_64 arm64 \n'), [])
  assert.deepEqual(architectureProblems('arm64 x86_64'), [])
  for (const text of ['arm64', 'x86_64', 'arm64 x86_64 arm64e', '']) {
    assert.equal(architectureProblems(text).length, 1, text)
  }
})

test('reads both versions and the identifier from Info.plist', () => {
  assert.deepEqual(plistProblems(plist(), '1.2.0'), [])
  assertOnly(plistProblems(plist(), '1.3.0'), [/version 1\.2\.0, not 1\.3\.0/, /version 1\.2\.0/])
  assertOnly(plistProblems('', '1.2.0'), [/missing/, /missing/, /missing/])
})
