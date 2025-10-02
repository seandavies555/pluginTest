#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

# Get the directory of this script in a relatively robust fashion (pun intended). See:
# http://www.binaryphile.com/bash/2020/01/12/determining-the-location-of-your-script-in-bash.html
here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)

sudo apt-get update

# Define the path to your package list file
PACKAGE_FILE="$here/../apt-packages.txt"

# Declare an empty array
declare -a packages_to_install

# Read each line from the file into the array
while IFS= read -r line; do
    # Remove leading/trailing whitespace and skip empty lines
    trimmed_line=$(echo "$line" | xargs)
    if [[ -n "$trimmed_line" ]]; then
        packages_to_install+=("$trimmed_line")
    fi
done < "$PACKAGE_FILE"

# Check if the array is not empty before attempting installation
if [[ ${#packages_to_install[@]} -gt 0 ]]; then
    echo "Installing the following packages: ${packages_to_install[@]}"
    # Install all packages simultaneously using apt
    sudo apt install -y --no-install-recommends --no-install-suggests "${packages_to_install[@]}"
else
    echo "No packages found in $PACKAGE_FILE to install."
fi
