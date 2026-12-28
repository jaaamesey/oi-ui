# n todos, versions..
n=$1; shift
cd /home/user/oi-ui-bench; adds=$(printf 'AS%.0s' $(seq $n)); m=$((n*2+2)); go=$(printf 'R%.0s' $(seq $m)); back=$(printf 'L%.0s' $(seq $m))
for d in $*; do (rm -f /tmp/$d-$n.sav; timeout 50 target/gba /tmp/$d.gba /tmp/$d-$n.sav wait 300 press "$adds" wait 60 press "$go" shot /tmp/$d-$n-down.ppm press "$back" shot /tmp/$d-$n-up.ppm > /tmp/gba-$d-$n.log 2>&1) & done; wait
