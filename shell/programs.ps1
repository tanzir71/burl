# Inventory for generated commands. No user profile or project modules.
$env:PSModulePath = Join-Path $PSHOME 'Modules'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
"PowerShell $($PSVersionTable.PSVersion)"
Import-Module Microsoft.PowerShell.Utility -ErrorAction Ignore
Get-Command -CommandType Cmdlet,Alias,Function -ErrorAction Ignore | ForEach-Object {
    if ($_.Name -match '^[a-zA-Z][a-zA-Z0-9._-]*$') {
        if ($_.CommandType -eq 'Cmdlet') {
            $params = $_.Parameters
            if ($_.Name -in 'Get-ChildItem','Get-Item','Get-Content','Set-Content','New-Item') {
                $params = (Get-Command -Name $_.Name -ArgumentList '.').Parameters
            }
            $names = @($params.Keys) + @($params.Values.Aliases)
            if ($names) { "$($_.Name) -$($names -join ' -')" }
            else { $_.Name }
        } else {
            $_.Name
        }
    }
}
