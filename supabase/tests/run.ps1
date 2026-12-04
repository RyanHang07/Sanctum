# Runs the SQL tests in a throwaway Postgres container: stub.sql (the parts of Supabase the sync
# migrations use), then the sync migrations in order, then every *.test.sql here.
# Needs Docker running. Usage, from the repo root:  powershell -File supabase/tests/run.ps1
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$migrations = Join-Path (Split-Path -Parent $here) 'migrations'
$name = 'sanctum-sql-tests'
# The sync migrations start here; earlier ones (accounts, partners, note shares) need more of
# Supabase than the stub has and don't touch sync.
$first = '20261201120000'

docker rm -f $name 2>$null | Out-Null
docker run -d --name $name -e POSTGRES_PASSWORD=test postgres:16 | Out-Null
try {
    $ready = $false
    for ($i = 0; $i -lt 60; $i++) {
        # Over TCP: the image's first-boot server listens on its socket only, then restarts.
        docker exec $name pg_isready -h 127.0.0.1 -U postgres -q 2>$null
        if ($LASTEXITCODE -eq 0) { $ready = $true; break }
        Start-Sleep -Milliseconds 500
    }
    if (-not $ready) { throw 'Postgres did not start.' }

    function Invoke-Sql([string]$file) {
        Get-Content -Raw $file | docker exec -i $name psql -h 127.0.0.1 -U postgres -q -v ON_ERROR_STOP=1 -f -
        if ($LASTEXITCODE -ne 0) { throw "Failed: $file" }
    }

    Invoke-Sql (Join-Path $here 'stub.sql')
    Get-ChildItem $migrations -Filter *.sql | Where-Object { $_.Name -ge $first } | Sort-Object Name | ForEach-Object {
        Write-Host "migration $($_.Name)"
        Invoke-Sql $_.FullName
    }
    Get-ChildItem $here -Filter *.test.sql | Sort-Object Name | ForEach-Object {
        Write-Host "test $($_.Name)"
        Invoke-Sql $_.FullName
    }
    Write-Host 'All SQL tests passed.'
}
finally {
    docker rm -f $name | Out-Null
}
