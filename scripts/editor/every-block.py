import random

kind2 = 0  # lasts for the whole match


def plan_1():  # Scout
    global kind2
    print(enemy_ahead())
    print(ahead('drop'))
    print(ahead('wall'))
    print(can_move_toward('goal'))
    print(can_move_toward('enemy'))
    print(can_move_toward('checkpoint'))
    print(can_move_toward('scrap'))
    print(can_move_toward('repair'))
    print(have_card('move1'))
    print(game['mode'] == 'rally')
    print(me['kind'] == 2)
    print(distance('goal'))
    print(distance('enemy'))
    print(distance('checkpoint'))
    print(distance('scrap'))
    print(distance('repair'))
    print(number('health'))
    print(number('energy'))
    print(number('slots'))
    print(number('turn'))
    print(number('turns_left'))
    print(number('our_score'))
    print(number('their_score'))
    print(1 + 2)
    print(random.randint(1, 6))
    print(kind2)
    print(not enemy_ahead())
    kind2 += 1
    use('dash')
    wait()
    play('move1')


def plan_2():  # Trooper
    global kind2
    use('burst')
    move_away('enemy')
    move_away('checkpoint')
    move_away('scrap')
    move_away('repair')
    turn_to('enemy')
    use('brace')


def plan_3():  # Heavy
    global kind2
    use('lob')
    for count in range(3):
        move_toward('goal')
        move_toward('enemy')
        move_toward('checkpoint')
        move_toward('scrap')
        move_toward('repair')
    for _ in range(20):
        if full():
            break
        use('guard')


def think(new_game):
    start(new_game)
    orders = []
    for kind in range(3):  # Scout, Trooper, Heavy
        if choose(kind):
            if kind == 0:
                plan_1()
            if kind == 1:
                plan_2()
            if kind == 2:
                plan_3()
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


# blocks: {"blocks":{"languageVersion":0,"blocks":[{"type":"bot_plan","id":"b65","x":20,"y":0,"fields":{"WHO":"0"},"inputs":{"DO":{"block":{"type":"bot_say","id":"b64","inputs":{"WHAT":{"block":{"type":"bot_enemy_ahead","id":"b1"}}},"next":{"block":{"type":"bot_say","id":"b63","inputs":{"WHAT":{"block":{"type":"bot_ahead","id":"b2","fields":{"WHAT":"drop"}}}},"next":{"block":{"type":"bot_say","id":"b62","inputs":{"WHAT":{"block":{"type":"bot_ahead","id":"b3","fields":{"WHAT":"wall"}}}},"next":{"block":{"type":"bot_say","id":"b61","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b4","fields":{"PLACE":"goal"}}}},"next":{"block":{"type":"bot_say","id":"b60","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b5","fields":{"PLACE":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b59","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b6","fields":{"PLACE":"checkpoint"}}}},"next":{"block":{"type":"bot_say","id":"b58","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b7","fields":{"PLACE":"scrap"}}}},"next":{"block":{"type":"bot_say","id":"b57","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b8","fields":{"PLACE":"repair"}}}},"next":{"block":{"type":"bot_say","id":"b56","inputs":{"WHAT":{"block":{"type":"bot_have","id":"b9","fields":{"CARD":"move1"}}}},"next":{"block":{"type":"bot_say","id":"b55","inputs":{"WHAT":{"block":{"type":"bot_mode","id":"b10","fields":{"MODE":"rally"}}}},"next":{"block":{"type":"bot_say","id":"b54","inputs":{"WHAT":{"block":{"type":"bot_kind","id":"b11","fields":{"KIND":"2"}}}},"next":{"block":{"type":"bot_say","id":"b53","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b12","fields":{"PLACE":"goal"}}}},"next":{"block":{"type":"bot_say","id":"b52","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b13","fields":{"PLACE":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b51","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b14","fields":{"PLACE":"checkpoint"}}}},"next":{"block":{"type":"bot_say","id":"b50","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b15","fields":{"PLACE":"scrap"}}}},"next":{"block":{"type":"bot_say","id":"b49","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b16","fields":{"PLACE":"repair"}}}},"next":{"block":{"type":"bot_say","id":"b48","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b17","fields":{"WHAT":"health"}}}},"next":{"block":{"type":"bot_say","id":"b47","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b18","fields":{"WHAT":"energy"}}}},"next":{"block":{"type":"bot_say","id":"b46","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b19","fields":{"WHAT":"slots"}}}},"next":{"block":{"type":"bot_say","id":"b45","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b20","fields":{"WHAT":"turn"}}}},"next":{"block":{"type":"bot_say","id":"b44","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b21","fields":{"WHAT":"turns_left"}}}},"next":{"block":{"type":"bot_say","id":"b43","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b22","fields":{"WHAT":"our_score"}}}},"next":{"block":{"type":"bot_say","id":"b42","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b23","fields":{"WHAT":"their_score"}}}},"next":{"block":{"type":"bot_say","id":"b41","inputs":{"WHAT":{"block":{"type":"math_arithmetic","id":"b26","fields":{"OP":"ADD"},"inputs":{"A":{"shadow":{"type":"math_number","id":"b24","fields":{"NUM":1}}},"B":{"shadow":{"type":"math_number","id":"b25","fields":{"NUM":2}}}}}}},"next":{"block":{"type":"bot_say","id":"b40","inputs":{"WHAT":{"block":{"type":"math_random_int","id":"b29","inputs":{"FROM":{"shadow":{"type":"math_number","id":"b27","fields":{"NUM":1}}},"TO":{"shadow":{"type":"math_number","id":"b28","fields":{"NUM":6}}}}}}},"next":{"block":{"type":"bot_say","id":"b39","inputs":{"WHAT":{"block":{"type":"variables_get","id":"b30","fields":{"VAR":{"id":"v1"}}}}},"next":{"block":{"type":"bot_say","id":"b38","inputs":{"WHAT":{"block":{"type":"logic_negate","id":"b32","inputs":{"BOOL":{"block":{"type":"bot_enemy_ahead","id":"b31"}}}}}},"next":{"block":{"type":"math_change","id":"b37","fields":{"VAR":{"id":"v1"}},"inputs":{"DELTA":{"shadow":{"type":"math_number","id":"b33","fields":{"NUM":1}}}},"next":{"block":{"type":"bot_use","id":"b36","fields":{"ACTION":"dash"},"next":{"block":{"type":"bot_wait","id":"b35","next":{"block":{"type":"bot_play","id":"b34","fields":{"CARD":"move1"}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}},{"type":"bot_plan","id":"b73","x":420,"y":0,"fields":{"WHO":"1"},"inputs":{"DO":{"block":{"type":"bot_use","id":"b72","fields":{"ACTION":"burst"},"next":{"block":{"type":"bot_away","id":"b71","fields":{"PLACE":"enemy"},"next":{"block":{"type":"bot_away","id":"b70","fields":{"PLACE":"checkpoint"},"next":{"block":{"type":"bot_away","id":"b69","fields":{"PLACE":"scrap"},"next":{"block":{"type":"bot_away","id":"b68","fields":{"PLACE":"repair"},"next":{"block":{"type":"bot_face","id":"b67","fields":{"PLACE":"enemy"},"next":{"block":{"type":"bot_use","id":"b66","fields":{"ACTION":"brace"}}}}}}}}}}}}}}}}},{"type":"bot_plan","id":"b84","x":420,"y":420,"fields":{"WHO":"2"},"inputs":{"DO":{"block":{"type":"bot_use","id":"b83","fields":{"ACTION":"lob"},"next":{"block":{"type":"controls_repeat_ext","id":"b82","inputs":{"TIMES":{"shadow":{"type":"math_number","id":"b74","fields":{"NUM":3}}},"DO":{"block":{"type":"bot_toward","id":"b79","fields":{"PLACE":"goal"},"next":{"block":{"type":"bot_toward","id":"b78","fields":{"PLACE":"enemy"},"next":{"block":{"type":"bot_toward","id":"b77","fields":{"PLACE":"checkpoint"},"next":{"block":{"type":"bot_toward","id":"b76","fields":{"PLACE":"scrap"},"next":{"block":{"type":"bot_toward","id":"b75","fields":{"PLACE":"repair"}}}}}}}}}}}},"next":{"block":{"type":"bot_fill","id":"b81","inputs":{"DO":{"block":{"type":"bot_use","id":"b80","fields":{"ACTION":"guard"}}}}}}}}}}}},{"type":"bot_wait","id":"b85","x":800,"y":0}]},"variables":[{"name":"kind","id":"v1"}]}
