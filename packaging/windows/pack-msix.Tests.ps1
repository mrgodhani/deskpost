# Run with: Invoke-Pester packaging/windows
# MakeAppx is replaced by a stub, so these tests need no Windows SDK.

BeforeAll {
    $script = Join-Path $PSScriptRoot 'pack-msix.ps1'
    $exe = Join-Path $TestDrive 'app.exe'
    Set-Content $exe 'not a real executable'
    $stub = Join-Path $TestDrive 'makeappx.ps1'
    Set-Content $stub 'Set-Content $args[5] "package"; exit 0'

    function Invoke-Pack([hashtable] $Overrides = @{}) {
        $arguments = @{
            IdentityName         = '12345Example.Deskpost'
            Publisher            = 'CN=00000000-0000-0000-0000-000000000000'
            PublisherDisplayName = 'Example Ltd'
            Version              = '1.2.3'
            Executable           = $exe
            OutputDirectory      = (Join-Path $TestDrive 'out')
            MakeAppx             = $stub
        }
        foreach ($key in $Overrides.Keys) { $arguments[$key] = $Overrides[$key] }
        & $script @arguments
    }

    function Get-Manifest {
        [xml] (Get-Content -Raw (Join-Path $TestDrive 'out/layout/AppxManifest.xml'))
    }
}

Describe 'pack-msix' {
    It 'fills in the manifest and returns the package path' {
        $package = Invoke-Pack
        $package | Should -BeLike '*Deskpost_1.2.3.0_x64.msix'
        $package | Should -Exist

        $manifest = Get-Manifest
        $manifest.Package.Identity.Name | Should -Be '12345Example.Deskpost'
        $manifest.Package.Identity.Version | Should -Be '1.2.3.0'
        $manifest.Package.Identity.ProcessorArchitecture | Should -Be 'x64'
        $manifest.OuterXml | Should -Not -Match '\{\{'
    }

    It 'stages every file the manifest refers to' {
        Invoke-Pack | Out-Null
        $paths = [regex]::Matches((Get-Manifest).OuterXml, 'Assets\\[\w.]+|deskpost\.exe').Value | Sort-Object -Unique
        $paths.Count | Should -Be 5
        foreach ($path in $paths) {
            Join-Path $TestDrive 'out/layout' ($path -replace '\\', '/') | Should -Exist
        }
    }

    It 'does not name a large tile without a wide one' {
        # MakeAppx rejects such a manifest. The stub does not read it.
        Invoke-Pack | Out-Null
        $tile = (Get-Manifest).Package.Applications.Application.VisualElements.DefaultTile
        $largeOnly = $tile.HasAttribute('Square310x310Logo') -and -not $tile.HasAttribute('Wide310x150Logo')
        $largeOnly | Should -BeFalse
    }

    It 'escapes characters that XML reserves' {
        Invoke-Pack @{ PublisherDisplayName = 'Example & Sons' } | Out-Null
        (Get-Manifest).Package.Properties.PublisherDisplayName | Should -Be 'Example & Sons'
    }

    It 'rejects the version <Value>' -ForEach @(
        @{ Value = '0.1.0' }, @{ Value = '1.2' }, @{ Value = '1.2.0-beta.1' }, @{ Value = '1.70000.0' }
    ) {
        { Invoke-Pack @{ Version = $Value } } | Should -Throw '*cannot be used for the Store*'
    }

    It 'names the identity values that are missing' {
        { Invoke-Pack @{ IdentityName = ''; Publisher = ' ' } } |
            Should -Throw '*MSIX_IDENTITY_NAME, MSIX_PUBLISHER.*'
    }

    It 'rejects a publisher that is not a distinguished name' {
        { Invoke-Pack @{ Publisher = 'Example Ltd' } } | Should -Throw "*must start with 'CN='*"
    }

    It 'says how to build a missing executable' {
        { Invoke-Pack @{ Executable = (Join-Path $TestDrive 'missing.exe') } } |
            Should -Throw '*pnpm tauri build --no-bundle*'
    }

    It 'fails when MakeAppx fails' {
        $failing = Join-Path $TestDrive 'failing.ps1'
        Set-Content $failing 'exit 3'
        { Invoke-Pack @{ MakeAppx = $failing } } | Should -Throw '*exit code 3*'
    }
}
