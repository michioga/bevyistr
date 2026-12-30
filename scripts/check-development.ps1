# Run from a FrontISTR checkout's sibling or pass -FrontISTR explicitly.
[CmdletBinding()]
param(
    [string]$FrontISTR = (Join-Path $PSScriptRoot '../../FrontISTR'),
    [string]$Solver = $env:FRONTISTR_EXECUTABLE,
    [string]$Partitioner = $env:FRONTISTR_PARTITIONER,
    [string]$Launcher = $env:FRONTISTR_MPI_LAUNCHER,
    [switch]$Full,
    [switch]$Extended,
    [string]$ContactSolver,
    [switch]$Package,
    [switch]$Offline,
    [ValidateRange(1, 256)][int]$Jobs = 2
)
$ErrorActionPreference = 'Stop'
function Resolve-CheckProgram([string]$Name, [string]$Fallback) {
    if (!$Name) { $Name = $Fallback }
    (Get-Command $Name -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
}
$source = (Resolve-Path -LiteralPath $FrontISTR).Path
$solverPath = Resolve-CheckProgram $Solver 'fistr1'
if (!$Partitioner) {
    $sibling = Join-Path (Split-Path $solverPath) ('hecmw_part1' + [IO.Path]::GetExtension($solverPath))
    if (Test-Path -LiteralPath $sibling -PathType Leaf) { $Partitioner = $sibling }
}
$vars = @{
    FRONTISTR_EXECUTABLE = $solverPath
    FRONTISTR_PARTITIONER = Resolve-CheckProgram $Partitioner 'hecmw_part1'
    FRONTISTR_MPI_LAUNCHER = Resolve-CheckProgram $Launcher 'mpiexec'
    BEVYISTR_TUTORIAL_DIR = Join-Path $source 'tutorial'
    OMP_NUM_THREADS = '1'
    OPENBLAS_NUM_THREADS = '1'
}
$old = @{}
Push-Location -LiteralPath (Split-Path $PSScriptRoot)
try {
    foreach ($key in $vars.Keys) {
        $old[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $vars[$key])
        Write-Host "$key=$($vars[$key])"
    }
    $options = @('test','--workspace','--locked','--jobs',"$Jobs")
    if ($Offline) { $options += '--offline' }
    if ($Full -or $Package) {
        git diff --check HEAD
        if ($LASTEXITCODE) { throw 'Whitespace check failed' }
        python scripts/check-cnt-keywords.py $source
        if ($LASTEXITCODE) { throw 'Keyword check failed' }
        mdbook build docs
        if ($LASTEXITCODE) { throw 'Manual build failed' }
        cargo @options -- --quiet
        if ($LASTEXITCODE) { throw 'Workspace tests failed' }
    }
    # Use Cargo's current workspace artifacts, never a cached executable glob.
    function Invoke-FrontistrCases([string[]]$Cases) {
        $seen = @{}
        cargo @options --lib -- --ignored --test-threads=1 --nocapture @Cases |
            ForEach-Object {
                foreach ($case in $Cases) {
                    if ($_.StartsWith('test ') -and $_.Contains("::$case ...")) { $seen[$case] = $true }
                }
                if ($_ -notmatch '^running 0 tests|^test result: ok. 0 passed' -and $_) { Write-Host $_ }
            }
        if ($LASTEXITCODE) { throw 'FrontISTR tests failed' }
        foreach ($case in $Cases) {
            if (!$seen[$case]) { throw "Missing FrontISTR test: $case" }
        }
    }
    Invoke-FrontistrCases @('structural_restart::nonlinear','structural_restart::plastic',
        'structural_restart::friction','installed_restart_stop_resume')
    if ($Extended) {
        Invoke-FrontistrCases @('installed_edited_dynamic_12_and_13','installed_frequency_17',
            'installed_heat_16','installed_transient_heat_fluxes','installed_heat_films',
            'installed_heat_radiation','installed_heat_intervals','installed_heat_fixtemp',
            'installed_heat_sflux','installed_thermal_stress','installed_thermal_stress_f361',
            'installed_thermal_stress_readresult','installed_thermal_stress_series',
            'installed_thermal_stress_mpi')
        if ($ContactSolver) {
            $env:FRONTISTR_EXECUTABLE = Resolve-CheckProgram $ContactSolver $solverPath
        }
        Write-Host "Dynamic contact (MUMPS): $env:FRONTISTR_EXECUTABLE"
        Invoke-FrontistrCases @('installed_edited_dynamic_contact_14')
        $env:FRONTISTR_EXECUTABLE = $solverPath
        Write-Host 'Extended FrontISTR checks passed (15 cases).'
    }
    if ($Package) {
        & (Join-Path $PSScriptRoot 'check-release.ps1') -Offline:$Offline
    }
    Write-Host 'RESTART checks passed (4 cases, Direct and MPI). Nothing published.'
} finally {
    foreach ($key in $old.Keys) { [Environment]::SetEnvironmentVariable($key, $old[$key]) }
    Pop-Location
}

