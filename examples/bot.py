"""A small bot that the server runs for you. docs/API.md explains it, under "Hosted bots".

Change it, test it and publish it at https://rally.phin.tech/bots, or from the command line:
RALLY_KEY=rally_... node examples/hosted.mjs submit examples/bot.py
"""

DIRS = [(0, -1), (1, 0), (0, 1), (-1, 0)]  # north, east, south, west
# steps, which way relative to facing, quarter turns clockwise
MOVES = {
    'uturn': (0, 0, 2), 'left': (0, 0, 3), 'right': (0, 0, 1), 'back': (-1, 0, 0), 'slidel': (1, 3, 0),
    'slider': (1, 1, 0), 'move1': (1, 0, 0), 'move2': (2, 0, 0), 'move3': (3, 0, 0),
}
BELTS = '^>v<'


def tile(game, x, y):
    return game['board'][y][x] if 0 <= x < 15 and 0 <= y < 11 else 'O'  # off the board is a drop


def solid(game, x, y):
    return tile(game, x, y) in '#nesw' or any(square == y * 15 + x for square, _ in game['state']['crates'])


def goals(game):
    state, you = game['state'], game['you']
    if game['mode'] == 'rally':
        checkpoint = str(1 + state['score'][you] % 3)
        return [(x, y) for y in range(11) for x in range(15) if tile(game, x, y) == checkpoint]
    if game['mode'] == 'salvage':
        return [(square % 15, square // 15) for square in state['salvage']]
    return [(r['x'], r['y']) for r in state['robots'] if r['alive'] and r['seat'] != you]


def walk(game, at, move):
    """Where a card takes a robot if nobody is in the way, belts included. None if it falls."""
    x, y, facing = at
    steps, side, turn = move
    facing = (facing + turn) % 4
    dx, dy = DIRS[(facing + side + (2 if steps < 0 else 0)) % 4]
    for _ in range(abs(steps)):
        if solid(game, x + dx, y + dy):
            break
        x, y = x + dx, y + dy
        if tile(game, x, y) == 'O':
            return None
    if tile(game, x, y) in BELTS:
        dx, dy = DIRS[BELTS.index(tile(game, x, y))]
        if not solid(game, x + dx, y + dy):
            x, y = x + dx, y + dy
    return None if tile(game, x, y) == 'O' else (x, y, facing)


def distance(at, targets):
    x, y, facing = at
    dx, dy = DIRS[facing]
    near = min([abs(gx - x) + abs(gy - y) for gx, gy in targets] or [0])
    ahead = any((gx - x) * dx + (gy - y) * dy > 0 for gx, gy in targets)
    return near * 2 - (1 if ahead else 0)


def think(game):
    targets = goals(game)
    used = set()
    orders = []
    for robot in game['state']['robots']:
        if robot['seat'] != game['you']:
            continue
        at, energy, tape = (robot['x'], robot['y'], robot['dir']), 4, []
        for _ in range(5 if robot['alive'] else 0):
            options = []
            for i, card in enumerate(game['hand']):
                end = walk(game, at, MOVES[card['name']]) if i not in used else None
                if end:
                    options.append((distance(end, targets), i, end))
            if options and min(options)[0] < distance(at, targets):
                _, i, at = min(options)
                used.add(i)
                tape.append({'c': i})
            elif energy > 0:
                energy -= 1
                tape.append({'a': 'blast'})
        orders.append(tape)
    return orders
