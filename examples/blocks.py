def plan_1():  # every robot
    for _ in range(20):
        if full():
            break
        if enemy_ahead() and number('energy') > 0:
            use('blast')
        else:
            if can_move_toward('goal'):
                move_toward('goal')
            else:
                use('guard')


def think(new_game):
    start(new_game)
    orders = []
    for kind in range(3):  # Scout, Trooper, Heavy
        if choose(kind):
            plan_1()
        orders.append(me['tape'])
    return orders


# --- What the blocks above are made of ---

DIRS = [(0, -1), (1, 0), (0, 1), (-1, 0)]  # north, east, south, west
# steps, which way relative to facing, quarter turns clockwise
MOVES = {
    'uturn': (0, 0, 2), 'left': (0, 0, 3), 'right': (0, 0, 1), 'back': (-1, 0, 0), 'slidel': (1, 3, 0),
    'slider': (1, 1, 0), 'move1': (1, 0, 0), 'move2': (2, 0, 0), 'move3': (3, 0, 0),
}
BELTS = '^>v<'
SPECIAL = {'dash': 0, 'burst': 1, 'lob': 2}
FAR = 99
game = {}
me = {}  # the robot being programmed, where its program so far should leave it
used = set()
maps = {}


def start(new_game):
    global game, used, maps
    game, used, maps = new_game, set(), {}


def choose(kind):
    """Starts on a robot's program. False if it's out of the match."""
    global me
    robot = game['state']['robots'][game['you'] * 3 + kind]
    me = {'id': robot['id'], 'kind': kind, 'health': robot['hp'], 'at': (robot['x'], robot['y'], robot['dir']), 'energy': 4, 'tape': []}
    return robot['alive']


def tile(x, y):
    return game['board'][y][x] if 0 <= x < 15 and 0 <= y < 11 else 'O'  # off the board is a drop


def solid(x, y):
    return tile(x, y) in '#nesw' or any(square == y * 15 + x for square, _ in game['state']['crates'])


def full():
    return len(me['tape']) >= 5


def targets(thing):
    state = game['state']
    if thing == 'goal':
        thing = {'rally': 'checkpoint', 'salvage': 'scrap', 'survival': 'enemy'}[game['mode']]
    if thing == 'scrap':
        return [(square % 15, square // 15) for square in state['salvage']]
    if thing == 'enemy':
        return [(r['x'], r['y']) for r in state['robots'] if r['alive'] and r['seat'] != game['you']]
    sign = '+' if thing == 'repair' else str(1 + state['score'][game['you']] % 3)
    return [(x, y) for y in range(11) for x in range(15) if tile(x, y) == sign]


def steps_to(thing):
    """How many steps every square is from the nearest one, round walls and pits."""
    if thing not in maps:
        edge = targets(thing)
        steps = {spot: 0 for spot in edge}
        while edge:
            after = []
            for x, y in edge:
                for dx, dy in DIRS:
                    spot = (x + dx, y + dy)
                    if spot not in steps and tile(spot[0], spot[1]) != 'O' and not solid(spot[0], spot[1]):
                        steps[spot] = steps[(x, y)] + 1
                        after.append(spot)
            edge = after
        maps[thing] = steps
    return maps[thing]


def distance(thing):
    return steps_to(thing).get(me['at'][:2], FAR)


def walk(at, move):
    """Where a card takes a robot if nobody is in the way, belts included. None if it falls."""
    x, y, facing = at
    steps, side, turn = move
    facing = (facing + turn) % 4
    dx, dy = DIRS[(facing + side + (2 if steps < 0 else 0)) % 4]
    for _ in range(abs(steps)):
        if solid(x + dx, y + dy):
            break
        x, y = x + dx, y + dy
        if tile(x, y) == 'O':
            return None
    if tile(x, y) in BELTS:
        dx, dy = DIRS[BELTS.index(tile(x, y))]
        if not solid(x + dx, y + dy):
            x, y = x + dx, y + dy
    return None if tile(x, y) == 'O' else (x, y, facing)


def turns_to(thing, at):
    """Quarter turns before the way there is straight ahead."""
    steps = steps_to(thing)
    here = steps.get(at[:2], FAR)
    best = 3
    for turn, cost in ((0, 0), (1, 1), (3, 1), (2, 2)):
        dx, dy = DIRS[(at[2] + turn) % 4]
        if steps.get((at[0] + dx, at[1] + dy), FAR) < here:
            best = min(best, cost)
    return 0 if here == 0 else best


def bearing(thing, at):
    """Quarter turns before the nearest one is more or less in front."""
    x, y, facing = at
    spots = targets(thing)
    if not spots:
        return 0
    gx, gy = min(spots, key=lambda s: abs(s[0] - x) + abs(s[1] - y))
    ahead = (gx - x) * DIRS[facing][0] + (gy - y) * DIRS[facing][1]
    side = abs((gx - x) * DIRS[facing][1]) + abs((gy - y) * DIRS[facing][0])
    return 0 if ahead >= side else 1 if side >= -ahead else 2


def cards():
    return [(i, card['name']) for i, card in enumerate(game['hand']) if i not in used]


def best_card(cost, names=None):
    """The card that lowers the cost most without falling, or None if none does."""
    best, least = None, cost(me['at'])
    for i, name in cards():
        end = walk(me['at'], MOVES[name]) if names is None or name in names else None
        if end and cost(end) < least:
            best, least = i, cost(end)
    return best


def toward(thing):
    return best_card(lambda at: steps_to(thing).get(at[:2], FAR) * 3 + turns_to(thing, at))


def put(i):
    if i is None or full():
        return
    used.add(i)
    me['tape'].append({'c': i})
    me['at'] = walk(me['at'], MOVES[game['hand'][i]['name']]) or me['at']


def move_toward(thing):
    put(toward(thing))


def can_move_toward(thing):
    return not full() and toward(thing) is not None


def move_away(thing):
    put(best_card(lambda at: -steps_to(thing).get(at[:2], -FAR)))


def turn_to(thing):
    put(best_card(lambda at: bearing(thing, at), ('left', 'right', 'uturn')))


def have_card(name):
    return any(n == name for _, n in cards())


def play(name):
    found = [i for i, n in cards() if n == name]
    put(found[0] if found else None)


def use(action):
    cost = 2 if action in ('burst', 'lob') else 1
    if full() or me['energy'] < cost or SPECIAL.get(action, me['kind']) != me['kind']:
        return
    slot = {'a': action}
    if action == 'lob':
        x, y, _ = me['at']
        near = [(abs(ex - x) + abs(ey - y), ex, ey) for ex, ey in targets('enemy')]
        if not near or min(near)[0] > 6:
            return
        _, slot['x'], slot['y'] = min(near)
    if action == 'dash':
        me['at'] = walk(me['at'], MOVES['move1']) or me['at']
    me['energy'] -= cost
    me['tape'].append(slot)


def wait():
    if not full():
        me['tape'].append(None)


def enemy_ahead():
    """Whether a shot straight ahead would hit an enemy, if everyone stayed where they are."""
    x, y, facing = me['at']
    dx, dy = DIRS[facing]
    seats = {(r['x'], r['y']): r['seat'] for r in game['state']['robots'] if r['alive'] and r['id'] != me['id']}
    for _ in range(8):
        x, y = x + dx, y + dy
        if (x, y) in seats:
            return seats[(x, y)] != game['you']
        if solid(x, y) or not (0 <= x < 15 and 0 <= y < 11):
            return False
    return False


def ahead(what):
    x, y, facing = me['at']
    x, y = x + DIRS[facing][0], y + DIRS[facing][1]
    return solid(x, y) if what == 'wall' else tile(x, y) == 'O'


def number(what):
    you, state = game['you'], game['state']
    if what == 'health':
        return me['health']
    if what == 'energy':
        return me['energy']
    if what == 'slots':
        return 5 - len(me['tape'])
    if what == 'turn':
        return game['turn']
    if what == 'turns_left':
        return game['turns'] - game['turn']
    return state['score'][you if what == 'our_score' else 1 - you]


# blocks: {"blocks":{"languageVersion":0,"blocks":[{"type":"bot_plan","id":"b13","x":40,"y":40,"fields":{"WHO":"all"},"inputs":{"DO":{"block":{"type":"bot_fill","id":"b12","inputs":{"DO":{"block":{"type":"controls_ifelse","id":"b11","inputs":{"IF0":{"block":{"type":"logic_operation","id":"b5","fields":{"OP":"AND"},"inputs":{"A":{"block":{"type":"bot_enemy_ahead","id":"b1"}},"B":{"block":{"type":"logic_compare","id":"b4","fields":{"OP":"GT"},"inputs":{"A":{"block":{"type":"bot_number","id":"b2","fields":{"WHAT":"energy"}}},"B":{"shadow":{"type":"math_number","id":"b3","fields":{"NUM":0}}}}}}}}},"DO0":{"block":{"type":"bot_use","id":"b6","fields":{"ACTION":"blast"}}},"ELSE":{"block":{"type":"controls_ifelse","id":"b10","inputs":{"IF0":{"block":{"type":"bot_can","id":"b7","fields":{"PLACE":"goal"}}},"DO0":{"block":{"type":"bot_toward","id":"b8","fields":{"PLACE":"goal"}}},"ELSE":{"block":{"type":"bot_use","id":"b9","fields":{"ACTION":"guard"}}}}}}}}}}}}}}]}}
