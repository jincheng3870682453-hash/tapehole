def run():
    n = int(input("n = "))
    prices = [10, 20, 30]
    print("prices =", prices)
    print("first =", prices[0])
    prices[0] = prices[0] + n
    print("after =", prices)
    print("how many =", len(prices))
    extra = [n, n * 2]
    print("extra =", extra)
    prices.append(n)
    print("prices =", prices)
    total = 0
    for p in prices:
        total = total + p
    print("total =", total)
    return total


if __name__ == "__main__":
    run()
